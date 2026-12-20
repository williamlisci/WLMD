use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::State;

use crate::document_state::{OpenDocument, WatchRegistry};
use crate::file_manager::{self, SaveError};

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct AppState {
    documents: Mutex<HashMap<String, OpenDocument>>,
    watch_registry: Mutex<WatchRegistry>,
    file_locks: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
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

#[tauri::command]
pub async fn open_file(
    path: String,
    state: State<'_, AppState>,
) -> Result<DocumentResponse, CommandError> {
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
    if !registry.register(&tab_id, &canonical_path) {
        return Err(CommandError::Io {
            message: "unable to register the opened file".to_owned(),
        });
    }
    drop(registry);

    state
        .documents
        .lock()
        .map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?
        .insert(
            tab_id.clone(),
            OpenDocument {
                path: canonical_path,
                line_ending: normalized.line_ending,
                has_bom: normalized.has_bom,
            },
        );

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
        let path_lock = locks
            .entry(document.path.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        (document, path_lock)
    };
    let _guard = path_lock.lock().map_err(|error| CommandError::Io {
        message: error.to_string(),
    })?;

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
            return Err(CommandError::Conflict {
                disk_hash,
                disk_line_ending: disk_line_ending.into(),
                disk_has_bom,
            });
        }
        Err(SaveError::Io(error)) => return Err(CommandError::from(error)),
    };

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
pub fn close_tab(tab_id: String, state: State<'_, AppState>) -> Result<(), CommandError> {
    let removed = state
        .documents
        .lock()
        .map_err(|error| CommandError::Io {
            message: error.to_string(),
        })?
        .remove(&tab_id);
    if let Some(document) = removed {
        state
            .watch_registry
            .lock()
            .map_err(|error| CommandError::Io {
                message: error.to_string(),
            })?
            .unregister(&tab_id, &document.path);
        state
            .file_locks
            .lock()
            .map_err(|error| CommandError::Io {
                message: error.to_string(),
            })?
            .remove(&document.path);
    }
    Ok(())
}
