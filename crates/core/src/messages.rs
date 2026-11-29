//! Reading and writing one conversation.
//!
//! Text only. Media, albums and reactions are out of scope for now, so a photo
//! arrives as whatever caption it carried.

use serde::Serialize;

use crate::client::Connection;
use crate::dialogs;
use crate::telegram::TelegramError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i32,
    pub text: String,
    pub date: i64,
    pub outgoing: bool,
    /// Who wrote it, when that is not obvious. Empty in a conversation with
    /// one other person, where both sides are already known.
    pub sender: Option<String>,
}

/// The newest messages first, the way a chat is read from the bottom.
pub async fn history(
    connection: &Connection,
    chat: i64,
    limit: usize,
) -> Result<Vec<Message>, TelegramError> {
    let peer = dialogs::peer_ref(connection, chat).await?;
    let mut messages = connection.client().iter_messages(peer).limit(limit);
    let mut history = Vec::new();

    while let Some(message) = messages.next().await? {
        history.push(read(&message));
    }

    Ok(history)
}

/// Sends text and returns the message as Telegram stored it, so the interface
/// shows the real identifier and date rather than a guess.
pub async fn send(
    connection: &Connection,
    chat: i64,
    text: &str,
) -> Result<Message, TelegramError> {
    let peer = dialogs::peer_ref(connection, chat).await?;
    let sent = connection.client().send_message(peer, text).await?;

    Ok(read(&sent))
}

fn read(message: &grammers_client::message::Message) -> Message {
    Message {
        id: message.id(),
        text: message.text().to_owned(),
        date: message.date().as_second(),
        outgoing: message.outgoing(),
        sender: message
            .sender()
            .and_then(|peer| peer.name())
            .map(str::to_owned),
    }
}
