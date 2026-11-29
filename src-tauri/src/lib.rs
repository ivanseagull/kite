//! The desktop app around `kite-core`.

/// Builds the app and hands control to Tauri. Returns only when the app quits.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![version])
        .run(tauri::generate_context!())
        .expect("the app failed to start");
}

/// The version the interface shows. Comes from the core crate so there is one
/// place to change it.
#[tauri::command]
fn version() -> &'static str {
    kite_core::VERSION
}
