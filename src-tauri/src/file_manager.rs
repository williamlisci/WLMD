use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use wlmd::markdown_engine::LineEnding;

#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    Conflict {
        disk_hash: String,
        disk_line_ending: LineEnding,
        disk_has_bom: bool,
    },
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Conflict { .. } => formatter.write_str("file changed on disk"),
        }
    }
}

impl std::error::Error for SaveError {}

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);

pub fn hash_bytes(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{hash:016x}")
}

pub fn save_file_to_path(
    path: &Path,
    content: &str,
    expected_hash: &str,
    line_ending: LineEnding,
    has_bom: bool,
) -> Result<SaveOutcome, SaveError> {
    let disk_bytes = fs::read(path).map_err(SaveError::Io)?;
    let normalized = wlmd::markdown_engine::normalize_file_content(&disk_bytes)
        .map_err(|error| SaveError::Io(std::io::Error::other(error)))?;
    let disk_hash = hash_bytes(&disk_bytes);
    if disk_hash != expected_hash {
        return Err(SaveError::Conflict {
            disk_hash,
            disk_line_ending: normalized.line_ending,
            disk_has_bom: normalized.has_bom,
        });
    }

    let bytes = encode_content(content, line_ending, has_bom);
    write_atomic(path, &bytes).map_err(SaveError::Io)?;
    Ok(SaveOutcome {
        new_hash: hash_bytes(&bytes),
        line_ending,
        has_bom,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOutcome {
    pub new_hash: String,
    pub line_ending: LineEnding,
    pub has_bom: bool,
}

fn encode_content(content: &str, line_ending: LineEnding, has_bom: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(content.len() + usize::from(has_bom) * 3);
    if has_bom {
        bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
    }
    for character in content.chars() {
        if character == '\n' {
            match line_ending {
                LineEnding::Lf => bytes.push(b'\n'),
                LineEnding::Crlf => bytes.extend_from_slice(b"\r\n"),
                LineEnding::Cr => bytes.push(b'\r'),
            }
        } else {
            let mut buffer = [0; 4];
            bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
        }
    }
    bytes
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "file has no parent directory",
        )
    })?;
    let mut last_error = None;
    for _ in 0..8 {
        let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
        let temporary_path = parent.join(format!(".wlmd-{}-{sequence}.tmp", std::process::id()));
        let temporary = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                last_error = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        };
        let result = write_and_replace(temporary, &temporary_path, path, bytes);
        if result.is_err() {
            let _ = fs::remove_file(&temporary_path);
        }
        return result;
    }
    match last_error {
        Some(error) => Err(error),
        None => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate a temporary file",
        )),
    }
}

fn write_and_replace(
    mut temporary: File,
    temporary_path: &Path,
    destination: &Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    temporary.write_all(bytes)?;
    temporary.sync_all()?;
    drop(temporary);
    fs::rename(temporary_path, destination)
}

pub fn canonical_file_path(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = path.canonicalize()?;
    if !canonical.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is not a regular file",
        ));
    }
    Ok(canonical)
}
