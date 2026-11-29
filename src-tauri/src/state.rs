//! What the app holds while it runs.
//!
//! The database is open for the whole session. The vault is not: it appears
//! when a password unlocks it and goes away when the app locks again.

use kite_core::storage::Storage;
use kite_core::vault::Vault;
use tokio::sync::Mutex;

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
}
