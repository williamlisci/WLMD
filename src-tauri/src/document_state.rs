use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct OpenDocument {
    pub path: PathBuf,
    pub line_ending: crate::file_manager::LineEnding,
    pub has_bom: bool,
}

#[derive(Debug, Default)]
pub struct WatchRegistry {
    directories: HashMap<PathBuf, HashSet<String>>,
    open_files: HashMap<PathBuf, String>,
}

impl WatchRegistry {
    pub fn register(&mut self, tab_id: &str, path: &Path) -> bool {
        if self.open_files.contains_key(path) {
            return false;
        }
        let Some(directory) = path.parent() else {
            return false;
        };
        self.open_files
            .insert(path.to_path_buf(), tab_id.to_owned());
        self.directories
            .entry(directory.to_path_buf())
            .or_default()
            .insert(tab_id.to_owned());
        true
    }

    pub fn existing_tab(&self, path: &Path) -> Option<&str> {
        self.open_files.get(path).map(String::as_str)
    }

    pub fn unregister(&mut self, tab_id: &str, path: &Path) {
        self.open_files.remove(path);
        let Some(directory) = path.parent() else {
            return;
        };
        if let Some(tabs) = self.directories.get_mut(directory) {
            tabs.remove(tab_id);
            if tabs.is_empty() {
                self.directories.remove(directory);
            }
        }
    }

    pub fn tabs_for_directory(&self, directory: &Path) -> Option<&HashSet<String>> {
        self.directories.get(directory)
    }
}
