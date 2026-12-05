//! Domain logic for Kite.
//!
//! Everything that does not need a window lives here: the vault, account
//! storage, the Telegram client and the task engine. The Tauri crate around it
//! is a thin layer that exposes this to the interface.

pub mod accounts;
pub mod actions;
pub mod auth;
pub mod batches;
pub mod client;
pub mod connect;
pub mod credentials;
pub mod dialogs;
pub mod groups;
pub mod limits;
pub mod messages;
pub mod proxy;
pub mod scheduler;
pub mod session;
pub mod storage;
pub mod tasks;
pub mod telegram;
pub mod vault;

/// The version the app reports, taken from the crate manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_the_manifest() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
        assert!(VERSION.starts_with("0."));
    }
}
