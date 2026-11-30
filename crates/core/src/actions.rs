//! What a task actually does.
//!
//! Every action is one variant, stored in the queue as a kind and a payload
//! and turned back into itself when its turn comes. Adding another one is a
//! variant and an arm, with nothing else to touch.

use grammers_client::tl;
use grammers_session::Session;
use serde::{Deserialize, Serialize};

use crate::client::Connection;
use crate::dialogs;
use crate::messages;
use crate::telegram::TelegramError;

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("this payload is not an action kite knows: {0}")]
    Malformed(#[from] serde_json::Error),
    #[error("that is not a username or an invite link")]
    BadTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// The display name other people see.
    SetName {
        first: String,
        last: Option<String>,
    },
    /// A public username, a link to one, or a private invite link.
    JoinChat {
        target: String,
    },
    LeaveChat {
        chat: i64,
    },
    SendMessage {
        chat: i64,
        text: String,
    },
}

impl Action {
    /// The kind column, which is also what the interface shows.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::SetName { .. } => "set_name",
            Self::JoinChat { .. } => "join_chat",
            Self::LeaveChat { .. } => "leave_chat",
            Self::SendMessage { .. } => "send_message",
        }
    }

    pub fn payload(&self) -> Result<String, ActionError> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn decode(payload: &str) -> Result<Self, ActionError> {
        Ok(serde_json::from_str(payload)?)
    }

    pub async fn run(&self, connection: &Connection) -> Result<(), TelegramError> {
        match self {
            Self::SetName { first, last } => set_name(connection, first, last.as_deref()).await,
            Self::JoinChat { target } => join_chat(connection, target).await,
            Self::LeaveChat { chat } => leave_chat(connection, *chat).await,
            Self::SendMessage { chat, text } => {
                messages::send(connection, *chat, text).await?;
                Ok(())
            }
        }
    }
}

async fn set_name(
    connection: &Connection,
    first: &str,
    last: Option<&str>,
) -> Result<(), TelegramError> {
    connection
        .client()
        .invoke(&tl::functions::account::UpdateProfile {
            first_name: Some(first.to_owned()),
            // Telegram reads a missing field as "leave it alone", so clearing
            // the surname means sending an empty one rather than nothing.
            last_name: Some(last.unwrap_or_default().to_owned()),
            about: None,
        })
        .await?;

    Ok(())
}

async fn join_chat(connection: &Connection, target: &str) -> Result<(), TelegramError> {
    let client = connection.client();

    // A private link carries the hash the invite is accepted with. A public
    // one only carries a name, which has to be resolved first.
    if let Some(hash) = invite_hash(target) {
        client
            .invoke(&tl::functions::messages::ImportChatInvite {
                hash: hash.to_owned(),
            })
            .await?;
        return Ok(());
    }

    let username = username(target).ok_or_else(|| TelegramError::Unknown(target.to_owned()))?;
    let peer = client
        .resolve_username(&username)
        .await?
        .ok_or_else(|| TelegramError::Unknown(username.clone()))?;

    // Resolving puts the peer in the session, which is where the access hash
    // the join needs lives.
    let reference = connection
        .session()
        .peer_ref(peer.id())
        .await
        .ok()
        .flatten()
        .ok_or_else(|| TelegramError::Unknown(username.clone()))?;

    client.join_chat(reference).await?;

    Ok(())
}

async fn leave_chat(connection: &Connection, chat: i64) -> Result<(), TelegramError> {
    let peer = dialogs::peer_ref(connection, chat).await?;
    connection.client().delete_dialog(peer).await?;

    Ok(())
}

/// The part after the plus or the joinchat, for private links. None when the
/// target is an ordinary username.
fn invite_hash(target: &str) -> Option<&str> {
    let rest = strip_host(target.trim());

    rest.strip_prefix('+')
        .or_else(|| rest.strip_prefix("joinchat/"))
        .filter(|hash| !hash.is_empty())
}

/// A bare username, however it was written.
fn username(target: &str) -> Option<String> {
    let name = strip_host(target.trim()).trim_start_matches('@');
    let name = name.split(['/', '?']).next().unwrap_or_default();

    match name.is_empty() {
        true => None,
        false => Some(name.to_owned()),
    }
}

fn strip_host(target: &str) -> &str {
    let without_scheme = target
        .strip_prefix("https://")
        .or_else(|| target.strip_prefix("http://"))
        .unwrap_or(target);

    without_scheme
        .strip_prefix("t.me/")
        .or_else(|| without_scheme.strip_prefix("telegram.me/"))
        .unwrap_or(without_scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions() -> Vec<Action> {
        vec![
            Action::SetName {
                first: "Ivan".to_owned(),
                last: Some("Seagull".to_owned()),
            },
            Action::JoinChat {
                target: "@rustlang".to_owned(),
            },
            Action::LeaveChat { chat: -100123 },
            Action::SendMessage {
                chat: 42,
                text: "hello".to_owned(),
            },
        ]
    }

    #[test]
    fn an_action_survives_the_trip_through_the_queue() {
        for action in actions() {
            let payload = action.payload().unwrap();

            assert_eq!(Action::decode(&payload).unwrap(), action);
        }
    }

    #[test]
    fn the_kind_is_in_the_payload_too() {
        for action in actions() {
            let payload = action.payload().unwrap();

            assert!(payload.contains(action.kind()), "{payload}");
        }
    }

    #[test]
    fn every_kind_has_its_own_name() {
        let mut kinds: Vec<_> = actions().iter().map(Action::kind).collect();
        kinds.sort_unstable();
        kinds.dedup();

        assert_eq!(kinds.len(), actions().len());
    }

    #[test]
    fn a_payload_from_elsewhere_is_refused() {
        assert!(matches!(
            Action::decode("{\"kind\":\"launch_rockets\"}"),
            Err(ActionError::Malformed(_))
        ));
        assert!(Action::decode("not json").is_err());
    }

    #[test]
    fn a_username_is_found_however_it_was_written() {
        for written in [
            "rustlang",
            "@rustlang",
            "t.me/rustlang",
            "https://t.me/rustlang",
            "http://telegram.me/rustlang",
            "https://t.me/rustlang?start=now",
        ] {
            assert_eq!(username(written).as_deref(), Some("rustlang"), "{written}");
        }
    }

    #[test]
    fn a_private_link_is_not_a_username() {
        for link in [
            "https://t.me/+AbCdEf",
            "t.me/joinchat/AbCdEf",
            "https://t.me/joinchat/AbCdEf",
        ] {
            assert_eq!(invite_hash(link), Some("AbCdEf"), "{link}");
        }

        assert_eq!(invite_hash("https://t.me/rustlang"), None);
        assert_eq!(invite_hash("@rustlang"), None);
    }

    #[test]
    fn nothing_useful_gives_nothing() {
        assert_eq!(username(""), None);
        assert_eq!(username("https://t.me/"), None);
        assert_eq!(invite_hash("https://t.me/+"), None);
    }
}
