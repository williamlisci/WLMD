use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use serde::Serialize;
use tauri::{Manager, State};

use crate::document_state::{OpenDocument, WatchEventHandler, WatchRegistry};
use crate::file_manager::{self, SaveError, SelfWriteTracker};

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct AppState {
    documents: Mutex<HashMap<String, OpenDocument>>,
    watch_registry: Mutex<WatchRegistry>,
    file_locks: Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>,
    write_tracker: Arc<SelfWriteTracker>,
}

impl AppState {
    fn close_tab(&self, tab_id: &str) -> Result<(), CommandError> {
        let removed = self
            .documents
            .lock()
            .map_err(|error| CommandError::Io {
                message: error.to_string(),
            })?
            .remove(tab_id);
        if let Some(document) = removed {
            self.watch_registry
                .lock()
                .map_err(|error| CommandError::Io {
                    message: error.to_string(),
                })?
                .unregister(tab_id, &document.path);
            let path_lock = {
                let mut locks = self.file_locks.lock().map_err(|error| CommandError::Io {
                    message: error.to_string(),
                })?;
                locks.retain(|_, lock| lock.strong_count() > 0);
                locks.get(&document.path).and_then(Weak::upgrade)
            };
            if let Some(path_lock) = path_lock {
                let _guard = path_lock.lock().map_err(|error| CommandError::Io {
                    message: error.to_string(),
                })?;
                self.write_tracker
                    .cancel(&document.path)
                    .map_err(CommandError::from)?;
            } else {
                self.write_tracker
                    .cancel(&document.path)
                    .map_err(CommandError::from)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandError {
    Io {
        message: String,
    },
    UnknownTab {
        tab_id: String,
    },
    Conflict {
        disk_hash: String,
        disk_line_ending: ApiLineEnding,
        disk_has_bom: bool,
    },
    Render {
        message: String,
    },
}

impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            message: error.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum ApiLineEnding {
    Lf,
    Crlf,
    Cr,
}

impl From<file_manager::LineEnding> for ApiLineEnding {
    fn from(line_ending: file_manager::LineEnding) -> Self {
        match line_ending {
            file_manager::LineEnding::Lf => Self::Lf,
            file_manager::LineEnding::Crlf => Self::Crlf,
            file_manager::LineEnding::Cr => Self::Cr,
        }
    }
}

#[derive(Serialize)]
pub struct DocumentResponse {
    tab_id: String,
    content: String,
    html: String,
    hash: String,
    line_ending: ApiLineEnding,
    has_bom: bool,
    doc_version: u64,
}

#[derive(Serialize)]
pub struct RenderResponse {
    request_id: u64,
    doc_version: u64,
    html: String,
}

#[derive(Serialize)]
pub struct SaveResponse {
    new_hash: String,
    line_ending: ApiLineEnding,
    has_bom: bool,
}

#[derive(Serialize)]
pub struct DiskVersionResponse {
    content: String,
    hash: String,
    line_ending: ApiLineEnding,
    has_bom: bool,
}

#[derive(Serialize, Clone)]
struct ExternalFileChange {
    tab_id: String,
    exists: bool,
    disk_hash: Option<String>,
}

fn is_markdown_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

#[tauri::command]
pub fn startup_file_paths() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .filter_map(|argument| {
            let path = PathBuf::from(argument);
            is_markdown_path(&path).then(|| path.to_string_lossy().into_owned())
        })
        .collect()
}

#[tauri::command]
pub async fn open_file(
    path: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<DocumentResponse, CommandError> {
    let requested_path = PathBuf::from(&path);
    if !is_markdown_path(&requested_path) {
        return Err(CommandError::Io {
            message: "Only Markdown (.md or .markdown) files can be opened".to_owned(),
        });
    }
    let (canonical_path, normalized, (hash, html)) =
        tauri::async_runtime::spawn_blocking(move || {
            let canonical_path = file_manager::canonical_file_path(&PathBuf::from(path))?;
            let bytes = std::fs::read(&canonical_path)?;
            let normalized = wlmd::markdown_engine::normalize_file_content(&bytes)
                .map_err(std::io::Error::other)?;
            let html = wlmd::markdown_engine::render_markdown(&normalized.content)
                .map_err(std::io::Error::other)?
                .html;
            Ok::<_, std::io::Error>((
                canonical_path,
                normalized,
                (file_manager::hash_bytes(&bytes), html),
            ))
        })
        .await
        .map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?
        .map_err(CommandError::from)?;
    let mut registry = state
        .watch_registry
        .lock()
        .map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?;
    if let Some(existing_tab_id) = registry.existing_tab(&canonical_path) {
        return Ok(DocumentResponse {
            tab_id: existing_tab_id.to_owned(),
            content: normalized.content,
            html,
            hash,
            line_ending: normalized.line_ending.into(),
            has_bom: normalized.has_bom,
            doc_version: 0,
        });
    }

    let tab_id = format!("tab-{}", NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed));
    let asset_root = canonical_path.parent().ok_or_else(|| CommandError::Io {
        message: "opened file has no parent directory".to_owned(),
    })?;
    let asset_resolver = app.state::<crate::asset_resolver::AssetResolver>();
    asset_resolver
        .register_tab_root(&tab_id, asset_root)
        .map_err(|error| CommandError::Io {
            message: format!("unable to register tab asset root: {error:?}"),
        })?;
    let tracker = Arc::clone(&state.write_tracker);
    let event_app = app.clone();
    let handler: WatchEventHandler = Arc::new(move |changed_tab_id, changed_path| {
        let event_app = event_app.clone();
        let tracker = Arc::clone(&tracker);
        std::thread::spawn(move || {
            let event = match std::fs::read(&changed_path) {
                Ok(bytes) => {
                    let disk_hash = file_manager::hash_bytes(&bytes);
                    match tracker.should_ignore(&changed_path, &disk_hash) {
                        Ok(true) => return,
                        Ok(false) => {}
                        Err(error) => {
                            eprintln!("unable to check self-write event: {error}");
                        }
                    }
                    ExternalFileChange {
                        tab_id: changed_tab_id,
                        exists: true,
                        disk_hash: Some(disk_hash),
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => ExternalFileChange {
                    tab_id: changed_tab_id,
                    exists: false,
                    disk_hash: None,
                },
                Err(error) => {
                    eprintln!("unable to read changed file: {error}");
                    return;
                }
            };
            if let Err(error) = tauri::Emitter::emit(&event_app, "external-file-change", event) {
                eprintln!("unable to notify frontend about external file change: {error}");
            }
        });
    });
    let mut documents = state.documents.lock().map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?;
    documents.insert(
        tab_id.clone(),
        OpenDocument {
            path: canonical_path.clone(),
            line_ending: normalized.line_ending,
            has_bom: normalized.has_bom,
            doc_version: 0,
        },
    );
    let registered = registry.register(&tab_id, &canonical_path, handler);
    match registered {
        Ok(true) => {}
        Ok(false) => {
            documents.remove(&tab_id);
            let _ = asset_resolver.unregister_tab(&tab_id);
            return Err(CommandError::Io {
                message: "unable to register the opened file".to_owned(),
            });
        }
        Err(error) => {
            documents.remove(&tab_id);
            let _ = asset_resolver.unregister_tab(&tab_id);
            return Err(CommandError::from(error));
        }
    }
    drop(documents);
    drop(registry);

    Ok(DocumentResponse {
        tab_id,
        content: normalized.content,
        html,
        hash,
        line_ending: normalized.line_ending.into(),
        has_bom: normalized.has_bom,
        doc_version: 0,
    })
}

#[tauri::command]
pub async fn reload_file(
    tab_id: String,
    state: State<'_, AppState>,
) -> Result<DocumentResponse, CommandError> {
    let (path, next_doc_version) = {
        let documents = state.documents.lock().map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?;
        let document = documents
            .get(&tab_id)
            .ok_or_else(|| CommandError::UnknownTab {
                tab_id: tab_id.clone(),
            })?;
        (
            document.path.clone(),
            document.doc_version.saturating_add(1),
        )
    };
    let (normalized, hash, html) = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path)?;
        let normalized =
            wlmd::markdown_engine::normalize_file_content(&bytes).map_err(std::io::Error::other)?;
        let html = wlmd::markdown_engine::render_markdown(&normalized.content)
            .map_err(std::io::Error::other)?
            .html;
        Ok::<_, std::io::Error>((normalized, file_manager::hash_bytes(&bytes), html))
    })
    .await
    .map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?
    .map_err(CommandError::from)?;

    let mut documents = state.documents.lock().map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?;
    let document = documents
        .get_mut(&tab_id)
        .ok_or_else(|| CommandError::UnknownTab {
            tab_id: tab_id.clone(),
        })?;
    document.line_ending = normalized.line_ending;
    document.has_bom = normalized.has_bom;
    document.doc_version = next_doc_version;
    Ok(DocumentResponse {
        tab_id,
        content: normalized.content,
        html,
        hash,
        line_ending: normalized.line_ending.into(),
        has_bom: normalized.has_bom,
        doc_version: next_doc_version,
    })
}

#[tauri::command]
pub async fn read_external_file(
    tab_id: String,
    state: State<'_, AppState>,
) -> Result<DiskVersionResponse, CommandError> {
    let path = {
        let documents = state.documents.lock().map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?;
        documents
            .get(&tab_id)
            .map(|document| document.path.clone())
            .ok_or(CommandError::UnknownTab { tab_id })?
    };
    let (normalized, hash) = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(path)?;
        let normalized =
            wlmd::markdown_engine::normalize_file_content(&bytes).map_err(std::io::Error::other)?;
        Ok::<_, std::io::Error>((normalized, file_manager::hash_bytes(&bytes)))
    })
    .await
    .map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?
    .map_err(CommandError::from)?;

    Ok(DiskVersionResponse {
        content: normalized.content,
        hash,
        line_ending: normalized.line_ending.into(),
        has_bom: normalized.has_bom,
    })
}

#[tauri::command]
pub async fn render_markdown(
    tab_id: String,
    request_id: u64,
    doc_version: u64,
    content: String,
    state: State<'_, AppState>,
) -> Result<RenderResponse, CommandError> {
    if !state
        .documents
        .lock()
        .map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?
        .contains_key(&tab_id)
    {
        return Err(CommandError::UnknownTab { tab_id });
    }

    let html = tauri::async_runtime::spawn_blocking(move || {
        wlmd::markdown_engine::render_markdown(&content)
            .map(|rendered| rendered.html)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| CommandError::Render {
        message: error.to_string(),
    })?
    .map_err(|message| CommandError::Render { message })?;
    Ok(RenderResponse {
        request_id,
        doc_version,
        html,
    })
}

#[tauri::command]
pub fn save_file(
    tab_id: String,
    content: String,
    expected_hash: String,
    state: State<'_, AppState>,
) -> Result<SaveResponse, CommandError> {
    let (document, path_lock) = {
        let documents = state.documents.lock().map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?;
        let document = documents
            .get(&tab_id)
            .cloned()
            .ok_or_else(|| CommandError::UnknownTab {
                tab_id: tab_id.clone(),
            })?;
        let mut locks = state.file_locks.lock().map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?;
        locks.retain(|_, lock| lock.strong_count() > 0);
        let path_lock = locks
            .get(&document.path)
            .and_then(Weak::upgrade)
            .unwrap_or_else(|| Arc::new(Mutex::new(())));
        locks.insert(document.path.clone(), Arc::downgrade(&path_lock));
        (document, path_lock)
    };
    let _guard = path_lock.lock().map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?;

    state
        .write_tracker
        .begin(&document.path)
        .map_err(CommandError::from)?;
    let result = file_manager::save_file_to_path(
        &document.path,
        &content,
        &expected_hash,
        document.line_ending,
        document.has_bom,
    );
    let saved = match result {
        Ok(saved) => saved,
        Err(SaveError::Conflict {
            disk_hash,
            disk_line_ending,
            disk_has_bom,
        }) => {
            state
                .write_tracker
                .cancel(&document.path)
                .map_err(CommandError::from)?;
            return Err(CommandError::Conflict {
                disk_hash,
                disk_line_ending: disk_line_ending.into(),
                disk_has_bom,
            });
        }
        Err(SaveError::Io(error)) => {
            state
                .write_tracker
                .cancel(&document.path)
                .map_err(CommandError::from)?;
            return Err(CommandError::from(error));
        }
    };
    state
        .write_tracker
        .complete(&document.path, saved.new_hash.clone())
        .map_err(CommandError::from)?;

    let mut documents = state.documents.lock().map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?;
    if let Some(open_document) = documents.get_mut(&tab_id) {
        open_document.line_ending = saved.line_ending;
        open_document.has_bom = saved.has_bom;
    }
    Ok(SaveResponse {
        new_hash: saved.new_hash,
        line_ending: saved.line_ending.into(),
        has_bom: saved.has_bom,
    })
}

#[tauri::command]
pub fn close_tab(
    tab_id: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    state.close_tab(&tab_id)?;
    app.state::<crate::asset_resolver::AssetResolver>()
        .unregister_tab(&tab_id)
        .map_err(|error| CommandError::Io {
            message: format!("unable to unregister tab asset root: {error:?}"),
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AppState, OpenDocument, is_markdown_path};
    use crate::document_state::WatchEventHandler;
    use crate::file_manager::LineEnding;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    #[test]
    fn startup_arguments_only_accept_markdown_extensions() {
        assert!(is_markdown_path(Path::new("C:\\\\docs\\\\notes.md")));
        assert!(is_markdown_path(Path::new("C:\\\\docs\\\\notes.MARKDOWN")));
        assert!(!is_markdown_path(Path::new("C:\\\\docs\\\\image.png")));
    }

    #[test]
    fn close_tab_is_idempotent_and_drops_its_last_watcher() {
        let directory =
            std::env::temp_dir().join(format!("wlmd-close-tab-test-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join("notes.md");
        fs::write(&path, "notes").expect("create test file");
        let path = path.canonicalize().expect("canonicalize test file");
        let state = AppState::default();
        let handler: WatchEventHandler = Arc::new(|_, _| {});

        for index in 0..5 {
            let tab_id = format!("tab-{index}");
            state.documents.lock().expect("lock documents").insert(
                tab_id.clone(),
                OpenDocument {
                    path: path.clone(),
                    line_ending: LineEnding::Lf,
                    has_bom: false,
                    doc_version: 0,
                },
            );
            state
                .watch_registry
                .lock()
                .expect("lock registry")
                .register(&tab_id, &path, Arc::clone(&handler))
                .expect("register watcher");
            state
                .write_tracker
                .begin(&path)
                .expect("mark write in progress");

            state.close_tab(&tab_id).expect("close tab");
            state.close_tab(&tab_id).expect("close tab again");
            assert!(
                !state
                    .write_tracker
                    .should_ignore(&path, "unrelated-hash")
                    .expect("check cleared write flag")
            );
            assert_eq!(
                state
                    .watch_registry
                    .lock()
                    .expect("lock registry")
                    .watcher_count(),
                0
            );
        }
        let _ = fs::remove_dir_all(directory);
    }
}
