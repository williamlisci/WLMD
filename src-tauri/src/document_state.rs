use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use notify::RecursiveMode;
use notify_debouncer_mini::{DebouncedEventBatch, Debouncer, new_debouncer};

#[derive(Debug, Clone)]
pub struct OpenDocument {
    pub path: PathBuf,
    pub line_ending: crate::file_manager::LineEnding,
    pub has_bom: bool,
    pub doc_version: u64,
}

pub type WatchEventHandler = Arc<dyn Fn(String, PathBuf) + Send + Sync>;

struct DirectoryWatch {
    tabs: HashSet<String>,
    _watcher: Debouncer<notify::RecommendedWatcher>,
}

#[derive(Default)]
pub struct WatchRegistry {
    directories: HashMap<PathBuf, DirectoryWatch>,
    open_files: HashMap<PathBuf, String>,
    routes: Arc<Mutex<HashMap<PathBuf, String>>>,
}

impl WatchRegistry {
    pub fn register(
        &mut self,
        tab_id: &str,
        path: &Path,
        handler: WatchEventHandler,
    ) -> io::Result<bool> {
        let canonical_path = path.canonicalize()?;
        if self.open_files.contains_key(&canonical_path) {
            return Ok(false);
        }
        let directory = canonical_path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file has no parent"))?
            .canonicalize()?;

        if !self.directories.contains_key(&directory) {
            let routes = Arc::clone(&self.routes);
            let watched_directory = directory.clone();
            let watcher_handler = Arc::clone(&handler);
            let mut watcher =
                new_debouncer(Duration::from_millis(150), move |result| match result {
                    Ok(DebouncedEventBatch::Events(events)) => {
                        for event in events {
                            dispatch_after_delay(
                                event.path,
                                Arc::clone(&routes),
                                Arc::clone(&watcher_handler),
                            );
                        }
                    }
                    Ok(DebouncedEventBatch::Rescan) => {
                        let paths = match routes.lock() {
                            Ok(routes) => routes
                                .keys()
                                .filter(|path| path.parent() == Some(watched_directory.as_path()))
                                .cloned()
                                .collect::<Vec<_>>(),
                            Err(error) => {
                                eprintln!("unable to rescan watched files: {error}");
                                return;
                            }
                        };
                        for path in paths {
                            dispatch_after_delay(
                                path,
                                Arc::clone(&routes),
                                Arc::clone(&watcher_handler),
                            );
                        }
                    }
                    Err(error) => eprintln!("file watcher error: {error}"),
                    Ok(_) => {}
                })
                .map_err(io::Error::other)?;
            watcher
                .watcher()
                .watch(&directory, RecursiveMode::NonRecursive)
                .map_err(io::Error::other)?;
            self.directories.insert(
                directory.clone(),
                DirectoryWatch {
                    tabs: HashSet::new(),
                    _watcher: watcher,
                },
            );
        }

        self.routes
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(canonical_path.clone(), tab_id.to_owned());
        self.open_files.insert(canonical_path, tab_id.to_owned());
        if let Some(directory_watch) = self.directories.get_mut(&directory) {
            directory_watch.tabs.insert(tab_id.to_owned());
        }
        Ok(true)
    }

    pub fn existing_tab(&self, path: &Path) -> Option<&str> {
        self.open_files.get(path).map(String::as_str)
    }

    pub fn unregister(&mut self, tab_id: &str, path: &Path) {
        let Some(existing_tab_id) = self.open_files.get(path) else {
            return;
        };
        if existing_tab_id != tab_id {
            return;
        }
        self.open_files.remove(path);
        if let Ok(mut routes) = self.routes.lock() {
            routes.remove(path);
        } else {
            eprintln!("unable to remove a closed file from watcher routing");
        }

        let Some(directory) = path.parent() else {
            return;
        };
        if let Some(directory_watch) = self.directories.get_mut(directory) {
            directory_watch.tabs.remove(tab_id);
            if directory_watch.tabs.is_empty() {
                self.directories.remove(directory);
            }
        }
    }

    pub fn tabs_for_directory(&self, directory: &Path) -> Option<&HashSet<String>> {
        self.directories.get(directory).map(|watch| &watch.tabs)
    }

    pub fn watcher_count(&self) -> usize {
        self.directories.len()
    }
}

fn dispatch_after_delay(
    event_path: PathBuf,
    routes: Arc<Mutex<HashMap<PathBuf, String>>>,
    handler: WatchEventHandler,
) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        let Some(canonical_path) = canonical_or_removed_path(&event_path) else {
            return;
        };
        let tab_id = match routes.lock() {
            Ok(routes) => routes.get(&canonical_path).cloned(),
            Err(error) => {
                eprintln!("unable to route file watcher event: {error}");
                return;
            }
        };
        if let Some(tab_id) = tab_id {
            handler(tab_id, canonical_path);
        }
    });
}

fn canonical_or_removed_path(path: &Path) -> Option<PathBuf> {
    if let Ok(canonical_path) = path.canonicalize() {
        return Some(canonical_path);
    }
    let parent = path.parent()?.canonicalize().ok()?;
    Some(parent.join(path.file_name()?))
}

#[cfg(test)]
mod tests {
    use super::{WatchEventHandler, WatchRegistry};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    fn test_file() -> (PathBuf, PathBuf) {
        let sequence = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "wlmd-watcher-test-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join("notes.md");
        fs::write(&path, "notes").expect("create test file");
        (directory, path)
    }

    fn handler() -> WatchEventHandler {
        Arc::new(|_, _| {})
    }

    #[test]
    fn a_file_can_only_be_registered_to_one_tab() {
        let (directory, path) = test_file();
        let mut registry = WatchRegistry::default();
        let canonical_path = path.canonicalize().expect("canonicalize test file");
        let canonical_directory = directory.canonicalize().expect("canonicalize directory");

        assert!(
            registry
                .register("first-tab", &canonical_path, handler())
                .expect("register first tab")
        );
        assert!(
            !registry
                .register("second-tab", &canonical_path, handler())
                .expect("register duplicate tab")
        );
        assert_eq!(registry.existing_tab(&canonical_path), Some("first-tab"));
        assert_eq!(
            registry
                .tabs_for_directory(&canonical_directory)
                .map(|tabs| tabs.len()),
            Some(1)
        );
        assert_eq!(registry.watcher_count(), 1);

        registry.unregister("first-tab", &canonical_path);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn unregister_is_idempotent_and_drops_the_empty_directory_watcher() {
        let (directory, path) = test_file();
        let mut registry = WatchRegistry::default();
        let canonical_path = path.canonicalize().expect("canonicalize test file");
        let canonical_directory = directory.canonicalize().expect("canonicalize directory");

        assert!(
            registry
                .register("tab", &canonical_path, handler())
                .expect("register tab")
        );
        registry.unregister("tab", &canonical_path);
        registry.unregister("tab", &canonical_path);

        assert!(registry.existing_tab(&canonical_path).is_none());
        assert!(registry.tabs_for_directory(&canonical_directory).is_none());
        assert_eq!(registry.watcher_count(), 0);

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn files_in_one_directory_share_a_watcher_until_the_last_tab_closes() {
        let (directory, first_path) = test_file();
        let second_path = directory.join("second.md");
        fs::write(&second_path, "second").expect("create second test file");
        let first_path = first_path.canonicalize().expect("canonicalize first file");
        let second_path = second_path
            .canonicalize()
            .expect("canonicalize second file");
        let canonical_directory = directory.canonicalize().expect("canonicalize directory");
        let mut registry = WatchRegistry::default();

        assert!(
            registry
                .register("first-tab", &first_path, handler())
                .expect("register first tab")
        );
        assert!(
            registry
                .register("second-tab", &second_path, handler())
                .expect("register second tab")
        );
        assert_eq!(registry.watcher_count(), 1);
        assert_eq!(
            registry
                .tabs_for_directory(&canonical_directory)
                .map(|tabs| tabs.len()),
            Some(2)
        );

        registry.unregister("first-tab", &first_path);
        assert_eq!(registry.watcher_count(), 1);
        registry.unregister("second-tab", &second_path);
        assert_eq!(registry.watcher_count(), 0);
        let _ = fs::remove_dir_all(directory);
    }
}
