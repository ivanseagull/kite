//! Signing an account in, one step per call.
//!
//! An attempt outlives the command that started it, so it waits in app state
//! between steps. Every command takes it out of the map before awaiting and
//! puts it back after, so one account waiting on Telegram does not block the
//! others.

use kite_core::auth::{SignIn, Step};
use kite_core::connect;
use tauri::State;
use zeroize::Zeroizing;

use crate::error::AppError;
use crate::state::AppState;

/// Asks Telegram for a code. Calling it again on the same account throws the
/// previous attempt away, which is what resending the code comes down to.
#[tauri::command]
pub async fn sign_in_start(state: State<'_, AppState>, id: i64) -> Result<Step, AppError> {
    if let Some(previous) = state.sign_ins.lock().await.remove(&id) {
        previous.cancel().await;
    }

    // The vault guard is dropped before the request goes out, so the rest of
    // the app is not waiting on Telegram to answer.
    let (account, mut attempt) = {
        let vault = state.unlocked().await?;
        let account = state.storage.accounts().get(id).await?;
        let attempt = connect::sign_in(&state.storage, &vault, id).await?;
        (account, attempt)
    };

    match attempt.request_code(&account.phone).await {
        Ok(step) => {
            state.sign_ins.lock().await.insert(id, attempt);
            Ok(step)
        }
        Err(error) => {
            attempt.cancel().await;
            Err(error.into())
        }
    }
}

#[tauri::command]
pub async fn sign_in_code(
    state: State<'_, AppState>,
    id: i64,
    code: String,
) -> Result<Step, AppError> {
    let mut attempt = take(&state, id).await?;
    let step = attempt.submit_code(code.trim()).await;
    settle(&state, id, attempt, step).await
}

#[tauri::command]
pub async fn sign_in_password(
    state: State<'_, AppState>,
    id: i64,
    password: String,
) -> Result<Step, AppError> {
    let password = Zeroizing::new(password);
    let mut attempt = take(&state, id).await?;
    let step = attempt.submit_password(&password).await;
    settle(&state, id, attempt, step).await
}

#[tauri::command]
pub async fn sign_in_cancel(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    if let Some(attempt) = state.sign_ins.lock().await.remove(&id) {
        attempt.cancel().await;
    }
    Ok(())
}

async fn take(state: &State<'_, AppState>, id: i64) -> Result<SignIn, AppError> {
    state
        .sign_ins
        .lock()
        .await
        .remove(&id)
        .ok_or(AppError::OutOfOrder)
}

/// Puts the attempt back so a wrong answer can be retyped, or seals the
/// session and closes the connection once Telegram is satisfied.
async fn settle(
    state: &State<'_, AppState>,
    id: i64,
    attempt: SignIn,
    step: Result<Step, kite_core::auth::AuthError>,
) -> Result<Step, AppError> {
    match step {
        Ok(Step::Done) => {
            let (connection, session) = attempt.finish()?;
            {
                let vault = state.unlocked().await?;
                state
                    .storage
                    .accounts()
                    .set_session(&vault, id, &session)
                    .await?;
            }
            connection.close().await;
            Ok(Step::Done)
        }
        Ok(step) => {
            state.sign_ins.lock().await.insert(id, attempt);
            Ok(step)
        }
        Err(error) => {
            state.sign_ins.lock().await.insert(id, attempt);
            Err(error.into())
        }
    }
}
