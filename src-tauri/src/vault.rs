//! Creating, opening and closing the vault from the interface.

use serde::Serialize;
use tauri::State;
use zeroize::Zeroizing;

use crate::error::AppError;
use crate::state::AppState;

/// What the first screen has to decide between: ask for a new password, ask
/// for the existing one, or get out of the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultState {
    Missing,
    Locked,
    Unlocked,
}

#[tauri::command]
pub async fn vault_state(state: State<'_, AppState>) -> Result<VaultState, AppError> {
    if state.vault.lock().await.is_some() {
        return Ok(VaultState::Unlocked);
    }

    if state.storage.has_vault().await? {
        Ok(VaultState::Locked)
    } else {
        Ok(VaultState::Missing)
    }
}

#[tauri::command]
pub async fn vault_create(state: State<'_, AppState>, password: String) -> Result<(), AppError> {
    let password = Zeroizing::new(password);
    let vault = state.storage.create_vault(&password).await?;
    *state.vault.lock().await = Some(vault);
    Ok(())
}

#[tauri::command]
pub async fn vault_unlock(state: State<'_, AppState>, password: String) -> Result<(), AppError> {
    let password = Zeroizing::new(password);
    let vault = state.storage.unlock(&password).await?;
    *state.vault.lock().await = Some(vault);
    Ok(())
}

#[tauri::command]
pub async fn vault_lock(state: State<'_, AppState>) -> Result<(), AppError> {
    let attempts = std::mem::take(&mut *state.sign_ins.lock().await);
    for (_, attempt) in attempts {
        attempt.cancel().await;
    }

    let open = std::mem::take(&mut *state.connections.lock().await);
    for (_, connection) in open {
        connection.disconnect();
    }

    state.vault.lock().await.take();
    Ok(())
}
