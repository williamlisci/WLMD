use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use temp_app_lib::asset_resolver::{AssetError, AssetResolver};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(name: &str) -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("wlmd-{name}-{}-{sequence}", std::process::id()));
        fs::create_dir_all(&path).expect("temporary test directory should be created");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn resolver(root: &Path) -> AssetResolver {
    let resolver = AssetResolver::default();
    resolver
        .register_tab_root("tab-1", root)
        .expect("tab root should be registered");
    resolver
}

#[test]
fn decodes_percent_encoding_once_and_keeps_percent_sequences() {
    let directory = TestDirectory::new("one-decode");
    let file = directory.path().join("%2e%2e");
    fs::write(&file, b"inside").expect("test file should be written");
    let resolver = resolver(directory.path());

    let asset = resolver
        .resolve("tab-1", "/%252e%252e")
        .expect("encoded percent signs should be decoded once");
    assert_eq!(
        asset.path,
        file.canonicalize().expect("file should canonicalize")
    );
    assert_eq!(asset.bytes, b"inside");
}

#[test]
fn rejects_malformed_encoding_and_control_bytes() {
    let directory = TestDirectory::new("invalid-encoding");
    let resolver = resolver(directory.path());

    assert_eq!(
        resolver.resolve("tab-1", "/bad%2"),
        Err(AssetError::BadRequest)
    );
    assert_eq!(
        resolver.resolve("tab-1", "/bad%00name"),
        Err(AssetError::BadRequest)
    );
    assert_eq!(
        resolver.resolve("tab-1", "/bad%1fname"),
        Err(AssetError::BadRequest)
    );
}

#[test]
fn rejects_unc_device_and_drive_paths() {
    let directory = TestDirectory::new("path-prefixes");
    let resolver = resolver(directory.path());

    for path in [
        r"\\server\share\image.png",
        r"\\?\C:\image.png",
        r"\\.\C:\image.png",
        "/C:/image.png",
        "C%3A/image.png",
    ] {
        assert_eq!(
            resolver.resolve("tab-1", path),
            Err(AssetError::BadRequest),
            "must reject {path:?}"
        );
    }
}

#[test]
fn rejects_traversal_after_decoding_and_backslash_normalization() {
    let directory = TestDirectory::new("traversal");
    let resolver = resolver(directory.path());

    for path in ["/%2e%2e/secret", "/..%2Fsecret", r"/..\secret"] {
        assert_eq!(
            resolver.resolve("tab-1", path),
            Err(AssetError::BadRequest),
            "must reject {path:?}"
        );
    }
}

#[test]
fn joins_safe_components_under_the_registered_root() {
    let directory = TestDirectory::new("safe-components");
    fs::create_dir(directory.path().join("images")).expect("subdirectory should be created");
    let file = directory.path().join("images").join("photo one.png");
    fs::write(&file, b"image").expect("test file should be written");
    let resolver = resolver(directory.path());

    let asset = resolver
        .resolve("tab-1", "/./images//photo%20one.png")
        .expect("safe relative path should resolve");
    assert_eq!(
        asset.path,
        file.canonicalize().expect("file should canonicalize")
    );
}

#[test]
fn routes_static_localhost_uris_through_the_path_tab_id() {
    let directory = TestDirectory::new("uri-routing");
    let file = directory.path().join("photo.png");
    fs::write(&file, b"image").expect("test file should be written");
    let resolver = resolver(directory.path());
    let uri = "mdasset://localhost/tab-1/photo.png"
        .parse()
        .expect("asset URI should parse");

    let asset = resolver
        .resolve_uri(&uri)
        .expect("URI should route to its tab root");
    assert_eq!(
        asset.path,
        file.canonicalize().expect("file should canonicalize")
    );
}

#[test]
fn missing_files_return_not_found() {
    let directory = TestDirectory::new("missing");
    let resolver = resolver(directory.path());

    assert_eq!(
        resolver.resolve("tab-1", "/missing.png"),
        Err(AssetError::NotFound)
    );
}

#[cfg(windows)]
#[test]
fn rejects_symlinks_that_resolve_outside_the_root() {
    use std::os::windows::fs::symlink_file;

    let root = TestDirectory::new("symlink-root");
    let outside = TestDirectory::new("symlink-outside");
    let outside_file = outside.path().join("secret.png");
    fs::write(&outside_file, b"secret").expect("outside file should be written");
    let link = root.path().join("escape.png");
    match symlink_file(&outside_file, &link) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("skipping symlink assertion: creating symlinks is not permitted");
            return;
        }
        Err(error) => panic!("symlink should be created: {error}"),
    }
    let resolver = resolver(root.path());

    assert_eq!(
        resolver.resolve("tab-1", "/escape.png"),
        Err(AssetError::Forbidden)
    );
}

#[test]
fn rejects_directories_and_files_over_the_size_limit() {
    let directory = TestDirectory::new("file-validation");
    let oversized = directory.path().join("large.bin");
    fs::write(&oversized, vec![0; AssetResolver::MAX_FILE_SIZE + 1])
        .expect("oversized test file should be written");
    let resolver = resolver(directory.path());

    assert_eq!(resolver.resolve("tab-1", "/"), Err(AssetError::Forbidden));
    assert_eq!(
        resolver.resolve("tab-1", "/large.bin"),
        Err(AssetError::TooLarge)
    );
}
