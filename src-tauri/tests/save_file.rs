use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use temp_app_lib::file_manager::{LineEnding, SaveError, hash_bytes, save_file_to_path};

static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);

fn test_path() -> PathBuf {
    let id = NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("wlmd-save-test-{}-{id}.md", std::process::id()))
}

#[test]
fn saves_when_expected_hash_matches() {
    let path = test_path();
    let original = b"\xef\xbb\xbfbefore\r\n";
    fs::write(&path, original).expect("write fixture");

    let result = save_file_to_path(
        &path,
        "after\n",
        &hash_bytes(original),
        LineEnding::Crlf,
        true,
    )
    .expect("matching hash should save");

    assert_eq!(
        fs::read(&path).expect("read saved file"),
        b"\xef\xbb\xbfafter\r\n"
    );
    assert_eq!(result.new_hash, hash_bytes(b"\xef\xbb\xbfafter\r\n"));
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_conflict_without_modifying_disk() {
    let path = test_path();
    let original = b"external edit\r\n";
    fs::write(&path, original).expect("write fixture");

    let result = save_file_to_path(&path, "my edit\n", "stale-hash", LineEnding::Lf, false);

    assert!(matches!(result, Err(SaveError::Conflict { .. })));
    assert_eq!(fs::read(&path).expect("read unchanged file"), original);
    let _ = fs::remove_file(path);
}

#[test]
fn detects_line_ending_change_as_conflict() {
    let path = test_path();
    let original = b"first\r\nsecond\r\n";
    let externally_changed = b"first\nsecond\n";
    fs::write(&path, externally_changed).expect("write externally changed file");

    let result = save_file_to_path(
        &path,
        "my edit\n",
        &hash_bytes(original),
        LineEnding::Crlf,
        false,
    );

    assert!(matches!(result, Err(SaveError::Conflict { .. })));
    assert_eq!(
        fs::read(&path).expect("read unchanged file"),
        externally_changed
    );
    let _ = fs::remove_file(path);
}

#[test]
fn detects_bom_change_as_conflict() {
    let path = test_path();
    let original = b"\xef\xbb\xbfcontent\n";
    let externally_changed = b"content\n";
    fs::write(&path, externally_changed).expect("write externally changed file");

    let result = save_file_to_path(
        &path,
        "my edit\n",
        &hash_bytes(original),
        LineEnding::Lf,
        true,
    );

    assert!(matches!(result, Err(SaveError::Conflict { .. })));
    assert_eq!(
        fs::read(&path).expect("read unchanged file"),
        externally_changed
    );
    let _ = fs::remove_file(path);
}
