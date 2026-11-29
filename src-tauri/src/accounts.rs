//! Adding, listing and removing accounts from the interface.

use kite_core::accounts::{Account, NewAccount};
use tauri::State;

use crate::error::AppError;
use crate::state::AppState;

#[tauri::command]
pub async fn account_list(state: State<'_, AppState>) -> Result<Vec<Account>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.accounts().list().await?)
}

#[tauri::command]
pub async fn account_add(
    state: State<'_, AppState>,
    label: String,
    phone: String,
    api_id: i32,
    api_hash: String,
    proxy: Option<String>,
) -> Result<Account, AppError> {
    let new = NewAccount {
        label,
        phone,
        api_id,
        api_hash,
        proxy,
    };

    let vault = state.unlocked().await?;
    Ok(state.storage.accounts().add(&vault, new).await?)
}

#[tauri::command]
pub async fn account_remove(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.accounts().remove(id).await?)
}

#[tauri::command]
pub async fn account_set_proxy(
    state: State<'_, AppState>,
    id: i64,
    proxy: Option<String>,
) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state
        .storage
        .accounts()
        .set_proxy(id, proxy.as_deref())
        .await?)
}
