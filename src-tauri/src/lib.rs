//! The desktop app around `kite-core`.

mod accounts;
mod auth;
mod batches;
mod chats;
mod credentials;
mod engine;
mod error;
mod groups;
mod state;
mod vault;

use std::error::Error;
use std::path::PathBuf;

use kite_core::storage::Storage;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Builds the app and hands control to Tauri. Returns only when the app quits.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let path = database_path(app.handle())?;
            let storage = tauri::async_runtime::block_on(Storage::open(&path))?;
            app.manage(AppState::new(storage));
            engine::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            version,
            vault::vault_state,
            vault::vault_create,
            vault::vault_unlock,
            vault::vault_lock,
            accounts::account_list,
            accounts::account_add,
            accounts::account_remove,
            accounts::account_sign_out,
            accounts::account_set_proxy,
            groups::group_list,
            groups::group_create,
            groups::group_rename,
            groups::group_remove,
            groups::group_members,
            groups::group_of_account,
            groups::group_add_account,
            groups::group_remove_account,
            groups::group_set_accounts,
            credentials::credentials_ready,
            credentials::credentials_set,
            auth::sign_in_start,
            auth::sign_in_code,
            auth::sign_in_password,
            auth::sign_in_cancel,
            chats::chat_list,
            chats::chat_history,
            chats::chat_send,
            chats::account_disconnect,
            batches::batch_place,
            batches::batch_list,
            batches::batch_get,
            batches::batch_tasks,
            batches::batch_cancel,
            engine::task_add,
            engine::task_list,
            engine::task_cancel,
        ])
        .run(tauri::generate_context!())
        .expect("the app failed to start");
}

/// The version the interface shows. Comes from the core crate so there is one
/// place to change it.
#[tauri::command]
fn version() -> &'static str {
    kite_core::VERSION
}

fn database_path(app: &AppHandle) -> Result<PathBuf, Box<dyn Error>> {
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("kite.db"))
}
