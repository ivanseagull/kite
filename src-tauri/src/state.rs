//! What the app holds while it runs.
//!
//! The database is open for the whole session. The vault is not: it appears
//! when a password unlocks it and goes away when the app locks again.

use std::collections::HashMap;
use std::sync::Arc;

use kite_core::auth::SignIn;
use kite_core::client::Connection;
use kite_core::limits::Limits;
use kite_core::scheduler::Scheduler;
use kite_core::storage::Storage;
use kite_core::vault::Vault;
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};

use crate::error::AppError;

pub struct AppState {
    pub storage: Storage,
    pub scheduler: Scheduler,
    pub vault: Mutex<Option<Vault>>,
    /// Sign in attempts waiting for the next answer, by account.
    pub sign_ins: Mutex<HashMap<i64, SignIn>>,
    /// Open connections, by account. Shared rather than owned, so a request
    /// holds the connection and not the map.
    pub connections: Mutex<HashMap<i64, Arc<Connection>>>,
}

impl AppState {
    pub fn new(storage: Storage) -> Self {
        Self {
            scheduler: Scheduler::new(storage.clone(), Limits::default()),
            storage,
            vault: Mutex::new(None),
            sign_ins: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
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
