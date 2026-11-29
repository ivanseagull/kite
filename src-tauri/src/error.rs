//! One error type for everything the interface can be told.

use kite_core::storage::StorageError;
use kite_core::vault::VaultError;
use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("this database already holds a vault")]
    AlreadyInitialised,
    #[error("no vault has been created yet")]
    NotInitialised,
    #[error("the master password is wrong")]
    WrongPassword,
    #[error("{0}")]
    Internal(String),
}

impl AppError {
    fn kind(&self) -> &'static str {
        match self {
            Self::AlreadyInitialised => "already_initialised",
            Self::NotInitialised => "not_initialised",
            Self::WrongPassword => "wrong_password",
            Self::Internal(_) => "internal",
        }
    }
}

// The interface gets both halves: a tag it can branch on and a sentence it can
// show without knowing what the tag means.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut row = serializer.serialize_struct("AppError", 2)?;
        row.serialize_field("kind", self.kind())?;
        row.serialize_field("message", &self.to_string())?;
        row.end()
    }
}

impl From<VaultError> for AppError {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::WrongPassword => Self::WrongPassword,
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<StorageError> for AppError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::AlreadyInitialised => Self::AlreadyInitialised,
            StorageError::NotInitialised => Self::NotInitialised,
            StorageError::Vault(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}
