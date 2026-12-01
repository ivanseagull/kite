//! Groups of accounts, as the interface works with them.

use kite_core::groups::Group;
use tauri::State;

use crate::error::AppError;
use crate::state::AppState;

#[tauri::command]
pub async fn group_list(state: State<'_, AppState>) -> Result<Vec<Group>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().list().await?)
}

#[tauri::command]
pub async fn group_create(state: State<'_, AppState>, name: String) -> Result<Group, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().create(&name).await?)
}

#[tauri::command]
pub async fn group_rename(
    state: State<'_, AppState>,
    id: i64,
    name: String,
) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().rename(id, &name).await?)
}

#[tauri::command]
pub async fn group_remove(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().remove(id).await?)
}

/// The accounts in one group, as ids the list screen already knows.
#[tauri::command]
pub async fn group_members(state: State<'_, AppState>, id: i64) -> Result<Vec<i64>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().members(id).await?)
}

/// What one account belongs to, for the badges next to it.
#[tauri::command]
pub async fn group_of_account(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<Vec<Group>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().of_account(account_id).await?)
}

#[tauri::command]
pub async fn group_add_account(
    state: State<'_, AppState>,
    id: i64,
    account_id: i64,
) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.groups().add_account(id, account_id).await?)
}

#[tauri::command]
pub async fn group_remove_account(
    state: State<'_, AppState>,
    id: i64,
    account_id: i64,
) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state
        .storage
        .groups()
        .remove_account(id, account_id)
        .await?)
}

/// Replaces the membership wholesale, which is what a screen of checkboxes
/// sends when it is saved.
#[tauri::command]
pub async fn group_set_accounts(
    state: State<'_, AppState>,
    id: i64,
    account_ids: Vec<i64>,
) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state
        .storage
        .groups()
        .set_accounts(id, &account_ids)
        .await?)
}
