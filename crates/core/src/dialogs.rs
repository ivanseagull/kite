//! The chat list an account sees.
//!
//! Chats travel to the interface as one number each, the same identifier the
//! Bot API uses, because it already encodes what kind of peer it is. Turning
//! it back into something Telegram accepts needs the access hash, and that
//! stays in the session where it belongs.

use grammers_client::peer::Peer;
use grammers_client::tl;
use grammers_session::Session;
use grammers_session::types::{PeerId, PeerRef};
use serde::Serialize;

use crate::client::Connection;
use crate::telegram::TelegramError;

/// How much of the last message the list shows.
const PREVIEW: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    User,
    Group,
    Channel,
    Community,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: i64,
    pub kind: ChatKind,
    pub name: String,
    pub unread: i32,
    /// Telegram keeps pinned chats at the top of the list, and so do we.
    pub pinned: bool,
    pub last_message: Option<Preview>,
}

/// Enough of the last message to recognise the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub text: String,
    pub date: i64,
    pub outgoing: bool,
}

/// The most recent chats, newest first, as Telegram orders them.
pub async fn list(connection: &Connection, limit: usize) -> Result<Vec<Chat>, TelegramError> {
    let mut chats = Vec::new();
    let mut dialogs = connection.client().iter_dialogs();

    while chats.len() < limit {
        let Some(dialog) = dialogs.next().await? else {
            break;
        };

        chats.push(Chat {
            id: dialog.peer_id().bot_api_dialog_id_unchecked(),
            kind: kind_of(dialog.peer()),
            name: dialog.peer().name().unwrap_or_default().to_owned(),
            unread: unread_of(&dialog.raw),
            pinned: pinned_of(&dialog.raw),
            last_message: dialog.last_message.as_ref().map(|message| Preview {
                text: preview(message.text()),
                date: message.date().as_second(),
                outgoing: message.outgoing(),
            }),
        });
    }

    Ok(chats)
}

/// Turns the number the interface hands back into something Telegram accepts.
/// Only chats this account has already seen can be resolved, which is the
/// point: the access hash is per account.
pub async fn peer_ref(connection: &Connection, id: i64) -> Result<PeerRef, TelegramError> {
    let peer = PeerId::from_bot_api_dialog_id(id).ok_or(TelegramError::UnknownChat(id))?;

    connection
        .session()
        .peer_ref(peer)
        .await
        .ok()
        .flatten()
        .ok_or(TelegramError::UnknownChat(id))
}

fn kind_of(peer: &Peer) -> ChatKind {
    match peer {
        Peer::User(_) => ChatKind::User,
        Peer::Group(_) => ChatKind::Group,
        Peer::Channel(_) => ChatKind::Channel,
        Peer::Community(_) => ChatKind::Community,
    }
}

fn unread_of(dialog: &tl::enums::Dialog) -> i32 {
    match dialog {
        tl::enums::Dialog::Dialog(dialog) => dialog.unread_count,
        _ => 0,
    }
}

fn pinned_of(dialog: &tl::enums::Dialog) -> bool {
    match dialog {
        tl::enums::Dialog::Dialog(dialog) => dialog.pinned,
        _ => false,
    }
}

/// One line, short enough to sit in a row. Telegram messages can be several
/// kilobytes and the list only needs the beginning.
fn preview(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match single_line.char_indices().nth(PREVIEW) {
        None => single_line,
        Some((cut, _)) => format!("{}...", &single_line[..cut]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_message_is_its_own_preview() {
        assert_eq!(preview("see you tomorrow"), "see you tomorrow");
    }

    #[test]
    fn a_message_with_line_breaks_becomes_one_line() {
        assert_eq!(preview("first\n\nsecond   third"), "first second third");
    }

    #[test]
    fn a_long_message_is_cut_at_a_character_boundary() {
        let long = "я".repeat(200);
        let cut = preview(&long);

        assert!(cut.ends_with("..."));
        assert_eq!(cut.chars().count(), PREVIEW + 3);
    }

    #[test]
    fn the_identifier_survives_the_round_trip() {
        for id in [PeerId::user_unchecked(42), PeerId::channel_unchecked(42)] {
            let number = id.bot_api_dialog_id_unchecked();
            assert_eq!(PeerId::from_bot_api_dialog_id(number), Some(id));
        }
    }

    #[test]
    fn a_number_that_is_not_a_chat_is_refused() {
        assert_eq!(PeerId::from_bot_api_dialog_id(0), None);
    }
}
