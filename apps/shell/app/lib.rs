//! Every app is this file. What makes them different is in their `tauri.conf.json`.

/// Starts the app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    nbk_shell::run(tauri::generate_context!());
}
