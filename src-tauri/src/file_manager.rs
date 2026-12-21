use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
static NEXT_WRITE_TOKEN: AtomicU64 = AtomicU64::new(0);
const WRITE_FLAG_TIMEOUT: Duration = Duration::from_millis(800);
const WRITE_HASH_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
struct PendingWrite {
    token: u64,
    hash: Option<String>,
    active_until: Instant,
    hash_until: Instant,
}

#[derive(Debug, Default)]
pub struct SelfWriteTracker {
    writes: Arc<Mutex<std::collections::HashMap<PathBuf, PendingWrite>>>,
}

impl SelfWriteTracker {
    pub fn begin(&self, path: &Path) -> std::io::Result<()> {
        self.begin_at(path.to_path_buf(), Instant::now())
    }

    pub fn begin_at(&self, path: PathBuf, now: Instant) -> std::io::Result<()> {
        let token = NEXT_WRITE_TOKEN.fetch_add(1, Ordering::Relaxed);
        let mut writes = self
            .writes
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        writes.retain(|_, pending| pending.hash_until > now);
        writes.insert(
            path.clone(),
            PendingWrite {
                token,
                hash: None,
                active_until: now + WRITE_FLAG_TIMEOUT,
                hash_until: now + WRITE_HASH_TIMEOUT,
            },
        );
        drop(writes);
        self.schedule_expiration(path, token);
        Ok(())
    }

    pub fn complete(&self, path: &Path, new_hash: String) -> std::io::Result<()> {
        self.complete_at(path.to_path_buf(), new_hash, Instant::now())
    }

    pub fn complete_at(
        &self,
        path: PathBuf,
        new_hash: String,
        now: Instant,
    ) -> std::io::Result<()> {
        let token = NEXT_WRITE_TOKEN.fetch_add(1, Ordering::Relaxed);
        let mut writes = self
            .writes
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        writes.insert(
            path.clone(),
            PendingWrite {
                token,
                hash: Some(new_hash),
                active_until: now + WRITE_FLAG_TIMEOUT,
                hash_until: now + WRITE_HASH_TIMEOUT,
            },
        );
        drop(writes);
        self.schedule_expiration(path, token);
        Ok(())
    }

    pub fn cancel(&self, path: &Path) -> std::io::Result<()> {
        self.writes
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?
            .remove(path);
        Ok(())
    }

    pub fn should_ignore(&self, path: &Path, disk_hash: &str) -> std::io::Result<bool> {
        self.should_ignore_at(path, disk_hash, Instant::now())
    }

    pub fn should_ignore_at(
        &self,
        path: &Path,
        disk_hash: &str,
        now: Instant,
    ) -> std::io::Result<bool> {
        let mut writes = self
            .writes
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        writes.retain(|_, pending| pending.hash_until > now);
        let Some(pending) = writes.get(path) else {
            return Ok(false);
        };
        if pending.hash.is_none() && pending.active_until > now {
            return Ok(true);
        }
        if pending.hash.as_deref() == Some(disk_hash) {
            if let Some(pending) = writes.get_mut(path) {
                pending.active_until = now;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn schedule_expiration(&self, path: PathBuf, token: u64) {
        let writes = Arc::clone(&self.writes);
        std::thread::spawn(move || {
            std::thread::sleep(WRITE_HASH_TIMEOUT);
            if let Ok(mut writes) = writes.lock() {
                if writes
                    .get(&path)
                    .is_some_and(|pending| pending.token == token)
                {
                    writes.remove(&path);
                }
            } else {
                eprintln!("unable to expire a pending self-write flag");
            }
        });
    }
}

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
    let mut last_error = None;
    for attempt in 0..8 {
        match fs::rename(temporary_path, destination) {
            Ok(()) => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
                ) =>
            {
                last_error = Some(error);
                if attempt < 7 {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "could not replace the destination file",
        )
    }))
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
