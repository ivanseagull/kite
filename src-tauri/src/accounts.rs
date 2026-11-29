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
    proxy: Option<String>,
) -> Result<Account, AppError> {
    state.ensure_unlocked().await?;
    let new = NewAccount {
        label,
        phone,
        proxy,
    };

    Ok(state.storage.accounts().add(new).await?)
}

#[tauri::command]
pub async fn account_remove(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.accounts().remove(id).await?)
}

/// Forgets the session, which is what signing out comes down to.
#[tauri::command]
pub async fn account_sign_out(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.accounts().clear_session(id).await?)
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
