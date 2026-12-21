use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use tauri::http::{HeaderValue, Response, StatusCode, Uri};
use tauri::{Manager, Runtime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetError {
    BadRequest,
    Forbidden,
    NotFound,
    TooLarge,
    InternalServerError,
}

impl AssetError {
    fn status_code(self) -> StatusCode {
        match self {
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::InternalServerError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedAsset {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

#[derive(Debug, Default)]
pub struct AssetResolver {
    roots: RwLock<HashMap<String, PathBuf>>,
}

impl AssetResolver {
    pub const MAX_FILE_SIZE: usize = 20 * 1024 * 1024;

    pub fn register_tab_root(&self, tab_id: &str, root: &Path) -> Result<(), AssetError> {
        if tab_id.is_empty() || tab_id.chars().any(char::is_control) || is_unc(root) {
            return Err(AssetError::BadRequest);
        }
        let canonical_root = root.canonicalize().map_err(map_io_error)?;
        if !canonical_root.is_dir() {
            return Err(AssetError::Forbidden);
        }
        let mut roots = self
            .roots
            .write()
            .map_err(|_| AssetError::InternalServerError)?;
        roots.insert(tab_id.to_owned(), canonical_root);
        Ok(())
    }

    pub fn unregister_tab(&self, tab_id: &str) -> Result<(), AssetError> {
        self.roots
            .write()
            .map_err(|_| AssetError::InternalServerError)?
            .remove(tab_id);
        Ok(())
    }

    pub fn resolve(&self, tab_id: &str, encoded_path: &str) -> Result<ResolvedAsset, AssetError> {
        let decoded_path = percent_decode_once(encoded_path)?;
        validate_path(&decoded_path)?;
        let normalized = decoded_path.replace('\\', "/");
        let components = normalized
            .split('/')
            .filter(|component| !component.is_empty() && *component != ".")
            .map(|component| {
                if component == ".." {
                    Err(AssetError::BadRequest)
                } else {
                    Ok(component)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let root = self
            .roots
            .read()
            .map_err(|_| AssetError::InternalServerError)?
            .get(tab_id)
            .cloned()
            .ok_or(AssetError::NotFound)?;
        let mut candidate = root.clone();
        for component in components {
            candidate.push(OsStr::new(component));
        }

        let canonical_path = candidate.canonicalize().map_err(map_io_error)?;
        if !canonical_path.starts_with(&root) {
            return Err(AssetError::Forbidden);
        }
        let metadata = canonical_path.metadata().map_err(map_io_error)?;
        if !metadata.is_file() {
            return Err(AssetError::Forbidden);
        }
        if metadata.len() > Self::MAX_FILE_SIZE as u64 {
            return Err(AssetError::TooLarge);
        }
        let file = fs::File::open(&canonical_path).map_err(map_io_error)?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(Self::MAX_FILE_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(map_io_error)?;
        if bytes.len() > Self::MAX_FILE_SIZE {
            return Err(AssetError::TooLarge);
        }
        Ok(ResolvedAsset {
            content_type: content_type(&canonical_path),
            path: canonical_path,
            bytes,
        })
    }

    pub fn resolve_uri(&self, uri: &Uri) -> Result<ResolvedAsset, AssetError> {
        let host = uri.host().ok_or(AssetError::BadRequest)?;
        if host.eq_ignore_ascii_case("localhost") || host.eq_ignore_ascii_case("mdasset.localhost")
        {
            let path = uri.path().strip_prefix('/').ok_or(AssetError::BadRequest)?;
            let (tab_id, asset_path) = path.split_once('/').unwrap_or((path, ""));
            if tab_id.is_empty() {
                return Err(AssetError::BadRequest);
            }
            self.resolve(tab_id, asset_path)
        } else {
            self.resolve(host, uri.path())
        }
    }
}

pub fn register_protocol<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .manage(AssetResolver::default())
        .register_asynchronous_uri_scheme_protocol("mdasset", |context, request, responder| {
            let app_handle = context.app_handle().clone();
            let uri = request.uri().clone();
            std::thread::spawn(move || {
                let result = app_handle.state::<AssetResolver>().resolve_uri(&uri);
                responder.respond(response_for(result));
            });
        })
}

fn response_for(result: Result<ResolvedAsset, AssetError>) -> Response<Vec<u8>> {
    let mut response = match result {
        Ok(asset) => {
            let mut response = Response::new(asset.bytes);
            response
                .headers_mut()
                .insert("content-type", HeaderValue::from_static(asset.content_type));
            response
        }
        Err(error) => {
            let mut response = Response::new(Vec::new());
            *response.status_mut() = error.status_code();
            response
        }
    };
    response
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-store"));
    response
}

fn percent_decode_once(path: &str) -> Result<String, AssetError> {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).and_then(|byte| hex_value(*byte));
            let low = bytes.get(index + 2).and_then(|byte| hex_value(*byte));
            let (Some(high), Some(low)) = (high, low) else {
                return Err(AssetError::BadRequest);
            };
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| AssetError::BadRequest)?;
    if decoded.chars().any(char::is_control) {
        return Err(AssetError::BadRequest);
    }
    Ok(decoded)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn validate_path(path: &str) -> Result<(), AssetError> {
    if path.starts_with("\\\\") || path.starts_with("//") {
        return Err(AssetError::BadRequest);
    }
    if path
        .get(..2)
        .and_then(|prefix| prefix.as_bytes().get(0..2))
        .is_some_and(|prefix| prefix[0].is_ascii_alphabetic() && prefix[1] == b':')
    {
        return Err(AssetError::BadRequest);
    }
    if path
        .strip_prefix('/')
        .and_then(|relative| relative.split('/').next())
        .is_some_and(|component| {
            let bytes = component.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        })
    {
        return Err(AssetError::BadRequest);
    }
    Ok(())
}

fn is_unc(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let value = path.as_os_str().to_string_lossy();
        let normalized = value.to_ascii_lowercase();
        normalized.starts_with("\\\\?\\unc\\")
            || normalized.starts_with("\\\\.\\")
            || (normalized.starts_with("\\\\") && !normalized.starts_with("\\\\?\\"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn map_io_error(error: std::io::Error) -> AssetError {
    match error.kind() {
        std::io::ErrorKind::NotFound => AssetError::NotFound,
        std::io::ErrorKind::PermissionDenied => AssetError::Forbidden,
        _ => AssetError::Forbidden,
    }
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "jpeg" | "jpg" => "image/jpeg",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::{AssetError, AssetResolver};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn asset_requests_are_isolated_to_the_requesting_tab_root() {
        let sequence = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let base =
            std::env::temp_dir().join(format!("wlmd-tab-assets-{}-{sequence}", std::process::id()));
        let first_directory = base.join("first");
        let second_directory = base.join("second");
        fs::create_dir_all(&first_directory).expect("create first test directory");
        fs::create_dir_all(&second_directory).expect("create second test directory");
        fs::write(first_directory.join("shared.png"), b"first").expect("create first asset");
        fs::write(second_directory.join("private.png"), b"second").expect("create second asset");

        let resolver = AssetResolver::default();
        resolver
            .register_tab_root(
                "first-tab",
                &first_directory
                    .canonicalize()
                    .expect("canonicalize first root"),
            )
            .expect("register first root");
        resolver
            .register_tab_root(
                "second-tab",
                &second_directory
                    .canonicalize()
                    .expect("canonicalize second root"),
            )
            .expect("register second root");

        assert_eq!(
            resolver
                .resolve("first-tab", "shared.png")
                .expect("resolve first tab asset")
                .bytes,
            b"first"
        );
        assert_eq!(
            resolver.resolve("first-tab", "private.png"),
            Err(AssetError::NotFound)
        );
        assert_eq!(
            resolver
                .resolve("second-tab", "private.png")
                .expect("resolve second asset")
                .bytes,
            b"second"
        );

        let _ = fs::remove_dir_all(base);
    }
}
