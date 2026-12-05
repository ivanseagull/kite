//! Orders aimed at a whole group, as the interface places them.

use kite_core::actions::Action;
use kite_core::batches::{Batch, NewBatch};
use kite_core::tasks::{Task, now};
use tauri::State;

use crate::error::AppError;
use crate::state::AppState;

/// Places the order. What comes back already carries its counts, so the
/// screen can show the new batch without asking a second time.
#[tauri::command]
pub async fn batch_place(
    state: State<'_, AppState>,
    group_id: i64,
    action: Action,
) -> Result<Batch, AppError> {
    state.ensure_unlocked().await?;

    let batch = state
        .storage
        .batches()
        .place(
            NewBatch {
                group_id,
                kind: action.kind().to_owned(),
                payload: action.payload()?,
            },
            now(),
        )
        .await?;

    Ok(batch)
}

#[tauri::command]
pub async fn batch_list(state: State<'_, AppState>, limit: i64) -> Result<Vec<Batch>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.batches().list(limit).await?)
}

/// One batch with fresh counts, which is what the screen polls while the
/// queue works through it.
#[tauri::command]
pub async fn batch_get(state: State<'_, AppState>, id: i64) -> Result<Batch, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.batches().get(id).await?)
}

/// The tasks the order turned into, so a batch can be opened and read row by
/// row when something in it failed.
#[tauri::command]
pub async fn batch_tasks(state: State<'_, AppState>, id: i64) -> Result<Vec<Task>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.batches().tasks(id).await?)
}

/// Stops the rest of the order and answers with how many tasks it stopped.
#[tauri::command]
pub async fn batch_cancel(state: State<'_, AppState>, id: i64) -> Result<u64, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.batches().cancel(id, now()).await?)
}
