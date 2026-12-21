use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use temp_app_lib::document_state::{WatchEventHandler, WatchRegistry};
use temp_app_lib::file_manager::{SelfWriteTracker, hash_bytes};

#[test]
fn delayed_atomic_save_event_is_ignored_after_write_flag_expires() {
    let path = PathBuf::from(r"C:\documents\notes.md");
    let new_hash = hash_bytes(b"saved contents\r\n");
    let tracker = SelfWriteTracker::default();
    let now = Instant::now();

    tracker
        .begin_at(path.clone(), now)
        .expect("mark write in progress");
    tracker
        .complete_at(path.clone(), new_hash.clone(), now)
        .expect("record written hash");

    assert!(
        tracker
            .should_ignore_at(&path, &new_hash, now + Duration::from_secs(2))
            .expect("check late event")
    );
    assert!(
        tracker
            .should_ignore_at(&path, &new_hash, now + Duration::from_secs(2))
            .expect("check duplicate late event")
    );
}

#[test]
fn external_event_with_different_hash_is_not_ignored() {
    let path = PathBuf::from(r"C:\documents\notes.md");
    let tracker = SelfWriteTracker::default();
    let now = Instant::now();

    tracker
        .begin_at(path.clone(), now)
        .expect("mark write in progress");
    tracker
        .complete_at(path.clone(), hash_bytes(b"our save"), now)
        .expect("record written hash");

    assert!(
        !tracker
            .should_ignore_at(
                &path,
                &hash_bytes(b"external edit"),
                now + Duration::from_millis(100)
            )
            .expect("check external event")
    );
}

#[test]
fn watcher_routes_in_place_and_temp_file_rename_edits() {
    let directory =
        std::env::temp_dir().join(format!("wlmd-watcher-save-styles-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("create test directory");
    let path = directory.join("notes.md");
    fs::write(&path, "original").expect("create watched file");
    let canonical_path = path.canonicalize().expect("canonicalize watched file");
    let (sender, receiver) = mpsc::channel();
    let handler: WatchEventHandler = Arc::new(move |tab_id, changed_path| {
        let _ = sender.send((tab_id, changed_path));
    });
    let mut registry = WatchRegistry::default();
    assert!(
        registry
            .register("notes-tab", &canonical_path, handler)
            .expect("register watcher")
    );

    fs::write(&path, "Notepad++ in-place edit").expect("simulate in-place save");
    let (tab_id, changed_path) = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("receive in-place change");
    assert_eq!(tab_id, "notes-tab");
    assert_eq!(changed_path, canonical_path);

    let temporary_path = directory.join("notes.md.tmp");
    fs::write(&temporary_path, "VS Code and Notepad temp-file save")
        .expect("write replacement file");
    if fs::rename(&temporary_path, &path).is_err() {
        fs::remove_file(&path).expect("remove original before replacement");
        fs::rename(&temporary_path, &path).expect("rename replacement file");
    }
    let (tab_id, changed_path) = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("receive rename change");
    assert_eq!(tab_id, "notes-tab");
    assert_eq!(changed_path, canonical_path);

    registry.unregister("notes-tab", &canonical_path);
    let _ = fs::remove_dir_all(directory);
}
