//! What can go wrong once an account is talking to Telegram.
//!
//! Shared by everything that makes requests, because the interesting cases are
//! the same wherever the request came from.

use grammers_client::InvocationError;
use grammers_client::sender::RpcError;

#[derive(Debug, thiserror::Error)]
pub enum TelegramError {
    #[error("too many requests, wait {0} seconds")]
    FloodWait(u32),
    #[error("this account does not know chat {0}")]
    UnknownChat(i64),
    #[error("telegram does not know {0}")]
    Unknown(String),
    #[error("this account is not allowed to write there")]
    NotAllowed,
    #[error("telegram said: {0}")]
    Telegram(String),
}

impl From<InvocationError> for TelegramError {
    fn from(error: InvocationError) -> Self {
        match error {
            InvocationError::Rpc(error) => error.into(),
            other => Self::Telegram(other.to_string()),
        }
    }
}

impl From<RpcError> for TelegramError {
    fn from(error: RpcError) -> Self {
        match (error.code, error.name.as_str()) {
            (420, _) => Self::FloodWait(error.value.unwrap_or_default()),
            (_, "CHAT_WRITE_FORBIDDEN" | "USER_BANNED_IN_CHANNEL" | "PEER_FLOOD") => {
                Self::NotAllowed
            }
            (code, name) => Self::Telegram(format!("{name} ({code})")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(code: i32, name: &str, value: Option<u32>) -> RpcError {
        RpcError {
            code,
            name: name.to_owned(),
            value,
            caused_by: None,
        }
    }

    #[test]
    fn a_flood_wait_keeps_its_duration() {
        assert!(matches!(
            TelegramError::from(rpc(420, "FLOOD_WAIT", Some(30))),
            TelegramError::FloodWait(30)
        ));
    }

    #[test]
    fn being_muted_in_a_chat_is_one_case_whatever_telegram_calls_it() {
        for name in [
            "CHAT_WRITE_FORBIDDEN",
            "USER_BANNED_IN_CHANNEL",
            "PEER_FLOOD",
        ] {
            assert!(matches!(
                TelegramError::from(rpc(403, name, None)),
                TelegramError::NotAllowed
            ));
        }
    }

    #[test]
    fn anything_else_passes_through_with_its_name() {
        let error = TelegramError::from(rpc(400, "MESSAGE_EMPTY", None));

        assert!(
            matches!(error, TelegramError::Telegram(ref said) if said == "MESSAGE_EMPTY (400)")
        );
    }
}
