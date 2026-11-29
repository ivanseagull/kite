//! What the app holds while it runs.
//!
//! The database is open for the whole session. The vault is not: it appears
//! when a password unlocks it and goes away when the app locks again.

use kite_core::storage::Storage;
use kite_core::vault::Vault;
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};

use crate::error::AppError;

pub struct AppState {
    pub storage: Storage,
    pub vault: Mutex<Option<Vault>>,
}

impl AppState {
    pub fn new(storage: Storage) -> Self {
        Self {
            storage,
            vault: Mutex::new(None),
        }
    }

    /// The unlocked vault, held until the caller drops it.
    pub async fn unlocked(&self) -> Result<MappedMutexGuard<'_, Vault>, AppError> {
        MutexGuard::try_map(self.vault.lock().await, Option::as_mut).map_err(|_| AppError::Locked)
    }

    /// For the commands that touch no secret but still have no business
    /// running before a password has been given.
    pub async fn ensure_unlocked(&self) -> Result<(), AppError> {
        self.unlocked().await.map(drop)
    }
}
