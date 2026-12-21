pub mod asset_resolver;
pub mod commands;
pub mod document_state;
pub mod file_manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    asset_resolver::register_protocol(tauri::Builder::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::open_file,
            commands::render_markdown,
            commands::save_file,
            commands::reload_file,
            commands::read_external_file,
            commands::startup_file_paths,
            commands::close_tab
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
