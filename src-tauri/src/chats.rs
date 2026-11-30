//! Chats and conversations for one account.
//!
//! The connection is opened once and kept, because every request after the
//! first reuses the peers the session learned along the way.

use std::sync::Arc;

use kite_core::client::Connection;
use kite_core::dialogs::Chat;
use kite_core::messages::Message;
use kite_core::{connect, dialogs, messages};
use tauri::State;

use crate::credentials;
use crate::error::AppError;
use crate::state::AppState;

#[tauri::command]
pub async fn chat_list(
    state: State<'_, AppState>,
    id: i64,
    limit: usize,
) -> Result<Vec<Chat>, AppError> {
    let connection = connection(&state, id).await?;
    Ok(dialogs::list(&connection, limit).await?)
}

#[tauri::command]
pub async fn chat_history(
    state: State<'_, AppState>,
    id: i64,
    chat: i64,
    limit: usize,
) -> Result<Vec<Message>, AppError> {
    let connection = connection(&state, id).await?;
    Ok(messages::history(&connection, chat, limit).await?)
}

#[tauri::command]
pub async fn chat_send(
    state: State<'_, AppState>,
    id: i64,
    chat: i64,
    text: String,
) -> Result<Message, AppError> {
    let connection = connection(&state, id).await?;
    let sent = messages::send(&connection, chat, text.trim()).await?;

    // The session picked up whatever Telegram said along the way, including a
    // move to another datacenter, so it is worth keeping.
    let vault = state.unlocked().await?;
    connect::store_session(&state.storage, &vault, id, &connection).await?;

    Ok(sent)
}

#[tauri::command]
pub async fn account_disconnect(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    if let Some(connection) = state.connections.lock().await.remove(&id) {
        connection.disconnect();
    }
    Ok(())
}

/// The open connection for this account, resumed from its stored session the
/// first time it is asked for.
pub(crate) async fn connection(
    state: &State<'_, AppState>,
    id: i64,
) -> Result<Arc<Connection>, AppError> {
    if let Some(connection) = state.connections.lock().await.get(&id) {
        return Ok(Arc::clone(connection));
    }

    let credentials = credentials::resolve(state).await?;
    let connection = {
        let vault = state.unlocked().await?;
        Arc::new(connect::resume(&state.storage, &vault, id, &credentials).await?)
    };

    // Another request may have opened one while this was waiting. Keep
    // whichever landed first, so an account never has two connections.
    let mut open = state.connections.lock().await;
    Ok(Arc::clone(
        open.entry(id).or_insert_with(|| Arc::clone(&connection)),
    ))
}
