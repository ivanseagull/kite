//! The api_id and api_hash, asked for once and then never again.
//!
//! A packaged build can carry its own pair, which is what registering the app
//! at my.telegram.org is for. The environment is read at compile time, so the
//! hash never has to live in the repository.

use kite_core::credentials::ApiCredentials;
use tauri::State;
use zeroize::Zeroizing;

use crate::error::AppError;
use crate::state::AppState;

const BUILT_IN_ID: Option<&str> = option_env!("KITE_API_ID");
const BUILT_IN_HASH: Option<&str> = option_env!("KITE_API_HASH");

/// Whether anything still has to be asked for.
#[tauri::command]
pub async fn credentials_ready(state: State<'_, AppState>) -> Result<bool, AppError> {
    if built_in().is_some() {
        return Ok(true);
    }

    state.ensure_unlocked().await?;
    Ok(state.storage.credentials().exist().await?)
}

#[tauri::command]
pub async fn credentials_set(
    state: State<'_, AppState>,
    api_id: i32,
    api_hash: String,
) -> Result<(), AppError> {
    let vault = state.unlocked().await?;
    Ok(state
        .storage
        .credentials()
        .set(&vault, api_id, &api_hash)
        .await?)
}

/// The pair to connect with. A packaged build carries its own, and a self
/// built one falls back to whatever was typed into the credentials screen.
pub async fn resolve(state: &AppState) -> Result<ApiCredentials, AppError> {
    if let Some((api_id, api_hash)) = built_in() {
        return Ok(ApiCredentials {
            api_id,
            api_hash: Zeroizing::new(api_hash.to_owned()),
        });
    }

    let vault = state.unlocked().await?;
    Ok(state.storage.credentials().get(&vault).await?)
}

fn built_in() -> Option<(i32, &'static str)> {
    let api_id = BUILT_IN_ID?.parse().ok()?;
    Some((api_id, BUILT_IN_HASH?))
}
