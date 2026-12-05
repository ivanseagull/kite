//! One error type for everything the interface can be told.

use kite_core::accounts::AccountError;
use kite_core::actions::ActionError;
use kite_core::auth::AuthError;
use kite_core::batches::BatchError;
use kite_core::connect::ConnectError;
use kite_core::credentials::CredentialsError;
use kite_core::groups::GroupError;
use kite_core::storage::StorageError;
use kite_core::tasks::TaskError;
use kite_core::telegram::TelegramError;
use kite_core::vault::VaultError;
use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("the vault is locked")]
    Locked,
    #[error("there is no account with id {0}")]
    NotFound(i64),
    #[error("an account named {0} is already added")]
    DuplicateLabel(String),
    #[error("the number {0} is already added")]
    DuplicatePhone(String),
    #[error("no api credentials have been set")]
    NoCredentials,
    #[error("the api_id must be a positive number")]
    BadApiId,
    #[error("the api_hash is not 32 hex characters")]
    BadApiHash,
    #[error("this account has not signed in yet")]
    NotSignedIn,
    #[error("that code is not the one telegram sent")]
    InvalidCode,
    #[error("the code has expired, ask for a new one")]
    CodeExpired,
    #[error("that is not the password for this account")]
    InvalidPassword,
    #[error("telegram does not recognise this number")]
    UnknownNumber,
    #[error("this number is banned from telegram")]
    Banned,
    #[error("this number has no account yet, create one in an official client first")]
    NoAccount,
    #[error("too many attempts, wait {0} seconds")]
    FloodWait(u32),
    #[error("this step does not come next")]
    OutOfOrder,
    #[error("there is no group with id {0}")]
    NoGroup(i64),
    #[error("a group named {0} already exists")]
    DuplicateGroup(String),
    #[error("the group name is empty")]
    EmptyGroupName,
    #[error("there is no batch with id {0}")]
    NoBatch(i64),
    #[error("group {0} has no accounts in it")]
    EmptyGroup(i64),
    #[error("there is no task with id {0}")]
    NoTask(i64),
    #[error("task {0} has already finished")]
    TaskFinished(i64),
    #[error("this is not an action kite knows")]
    BadAction,
    #[error("this account does not know chat {0}")]
    UnknownChat(i64),
    #[error("telegram does not know {0}")]
    Unknown(String),
    #[error("this account is not allowed to write there")]
    NotAllowed,
    #[error("the label is empty")]
    EmptyLabel,
    #[error("{0} is not a phone number in international format")]
    BadPhone(String),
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
            Self::Locked => "locked",
            Self::NotFound(_) => "not_found",
            Self::DuplicateLabel(_) => "duplicate_label",
            Self::DuplicatePhone(_) => "duplicate_phone",
            Self::NoCredentials => "no_credentials",
            Self::BadApiId => "bad_api_id",
            Self::BadApiHash => "bad_api_hash",
            Self::NotSignedIn => "not_signed_in",
            Self::InvalidCode => "invalid_code",
            Self::CodeExpired => "code_expired",
            Self::InvalidPassword => "invalid_password",
            Self::UnknownNumber => "unknown_number",
            Self::Banned => "banned",
            Self::NoAccount => "no_account",
            Self::FloodWait(_) => "flood_wait",
            Self::OutOfOrder => "out_of_order",
            Self::NoGroup(_) => "no_group",
            Self::DuplicateGroup(_) => "duplicate_group",
            Self::EmptyGroupName => "empty_group_name",
            Self::NoBatch(_) => "no_batch",
            Self::EmptyGroup(_) => "empty_group",
            Self::NoTask(_) => "no_task",
            Self::TaskFinished(_) => "task_finished",
            Self::BadAction => "bad_action",
            Self::UnknownChat(_) => "unknown_chat",
            Self::Unknown(_) => "unknown",
            Self::NotAllowed => "not_allowed",
            Self::EmptyLabel => "empty_label",
            Self::BadPhone(_) => "bad_phone",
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

impl From<AccountError> for AppError {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::NotFound(id) => Self::NotFound(id),
            AccountError::DuplicateLabel(label) => Self::DuplicateLabel(label),
            AccountError::DuplicatePhone(phone) => Self::DuplicatePhone(phone),
            AccountError::EmptyLabel => Self::EmptyLabel,
            AccountError::BadPhone(phone) => Self::BadPhone(phone),
            AccountError::Storage(error) => error.into(),
            AccountError::Vault(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<GroupError> for AppError {
    fn from(error: GroupError) -> Self {
        match error {
            GroupError::NotFound(id) => Self::NoGroup(id),
            GroupError::DuplicateName(name) => Self::DuplicateGroup(name),
            GroupError::EmptyName => Self::EmptyGroupName,
            GroupError::NoSuchAccount(id) => Self::NotFound(id),
            GroupError::Storage(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<BatchError> for AppError {
    fn from(error: BatchError) -> Self {
        match error {
            BatchError::NotFound(id) => Self::NoBatch(id),
            BatchError::EmptyGroup(id) => Self::EmptyGroup(id),
            // The kind always comes from an [`Action`], so an empty one means
            // the action itself was not one.
            BatchError::EmptyKind => Self::BadAction,
            BatchError::Group(error) => error.into(),
            BatchError::Task(error) => error.into(),
            BatchError::Storage(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<CredentialsError> for AppError {
    fn from(error: CredentialsError) -> Self {
        match error {
            CredentialsError::Missing => Self::NoCredentials,
            CredentialsError::BadApiId => Self::BadApiId,
            CredentialsError::BadApiHash => Self::BadApiHash,
            CredentialsError::Storage(error) => error.into(),
            CredentialsError::Vault(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<AuthError> for AppError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::InvalidCode => Self::InvalidCode,
            AuthError::CodeExpired => Self::CodeExpired,
            AuthError::InvalidPassword => Self::InvalidPassword,
            AuthError::UnknownNumber => Self::UnknownNumber,
            AuthError::Banned => Self::Banned,
            AuthError::NoAccount => Self::NoAccount,
            AuthError::FloodWait(seconds) => Self::FloodWait(seconds),
            AuthError::OutOfOrder => Self::OutOfOrder,
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<ConnectError> for AppError {
    fn from(error: ConnectError) -> Self {
        match error {
            ConnectError::NotSignedIn => Self::NotSignedIn,
            ConnectError::Account(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<TelegramError> for AppError {
    fn from(error: TelegramError) -> Self {
        match error {
            TelegramError::FloodWait(seconds) => Self::FloodWait(seconds),
            TelegramError::UnknownChat(id) => Self::UnknownChat(id),
            TelegramError::Unknown(what) => Self::Unknown(what),
            TelegramError::NotAllowed => Self::NotAllowed,
            TelegramError::Telegram(said) => Self::Internal(said),
        }
    }
}

impl From<TaskError> for AppError {
    fn from(error: TaskError) -> Self {
        match error {
            TaskError::NotFound(id) => Self::NoTask(id),
            TaskError::Finished(id) => Self::TaskFinished(id),
            TaskError::Storage(error) => error.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<ActionError> for AppError {
    fn from(_: ActionError) -> Self {
        Self::BadAction
    }
}
