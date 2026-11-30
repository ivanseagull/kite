//! Running the queue in the background.
//!
//! One pass looks at every signed in account and lets the scheduler decide.
//! The pacing lives in the scheduler, so this loop can be dumb and frequent.

use std::sync::Arc;
use std::time::Duration;

use kite_core::actions::Action;
use kite_core::client::Connection;
use kite_core::scheduler::{Failure, Runner};
use kite_core::tasks::{NewTask, Task, now};
use tauri::{AppHandle, Manager, State};

use crate::chats;
use crate::error::AppError;
use crate::state::AppState;

/// How often the queue is looked at. Short, because a pass with nothing to do
/// is two reads from a local database.
const POLL: Duration = Duration::from_secs(1);

#[tauri::command]
pub async fn task_add(
    state: State<'_, AppState>,
    id: i64,
    action: Action,
) -> Result<Task, AppError> {
    state.ensure_unlocked().await?;

    let task = state
        .storage
        .tasks()
        .add(
            NewTask {
                account_id: id,
                kind: action.kind().to_owned(),
                payload: action.payload()?,
                run_after: None,
            },
            now(),
        )
        .await?;

    Ok(task)
}

#[tauri::command]
pub async fn task_list(
    state: State<'_, AppState>,
    id: i64,
    limit: i64,
) -> Result<Vec<Task>, AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.tasks().list(id, limit).await?)
}

#[tauri::command]
pub async fn task_cancel(state: State<'_, AppState>, task: i64) -> Result<(), AppError> {
    state.ensure_unlocked().await?;
    Ok(state.storage.tasks().cancel(task, now()).await?)
}

/// Starts the loop. It runs for as long as the app does.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(POLL).await;
            pass(&app).await;
        }
    });
}

/// Failures here are not reported anywhere on purpose. Anything that belongs
/// to a task is already written to its row by the scheduler, and anything
/// else is the account being unreachable, which the next pass retries.
async fn pass(app: &AppHandle) {
    let state = app.state::<AppState>();

    if state.vault.lock().await.is_none() {
        return;
    }

    let Ok(accounts) = state.storage.accounts().list().await else {
        return;
    };

    for account in accounts.iter().filter(|account| account.has_session) {
        // Asking the queue first keeps the app from opening a connection for
        // an account that has nothing to do.
        if matches!(state.storage.tasks().peek(account.id).await, Ok(None)) {
            continue;
        }

        let Ok(connection) = chats::connection(&state, account.id).await else {
            continue;
        };

        let runner = Work { connection };
        let _ = state
            .scheduler
            .tick(account.id, &runner, now(), rand::random())
            .await;
    }
}

/// Turns a stored task back into an action and runs it on the connection.
struct Work {
    connection: Arc<Connection>,
}

impl Runner for Work {
    async fn run(&self, task: &Task) -> Result<(), Failure> {
        // A payload this build cannot read will not become readable later.
        let action = Action::decode(&task.payload).map_err(|error| Failure {
            message: error.to_string(),
            flood_wait: None,
            permanent: true,
        })?;

        action.run(&self.connection).await.map_err(Failure::from)
    }
}
