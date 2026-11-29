//! Reading and writing one conversation.
//!
//! Text only: nothing is downloaded. A message that carries a photo or a file
//! is named rather than shown, so an empty bubble never appears where there
//! was something to see.

use grammers_client::media::Media;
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
    /// What came attached, as one word. None for a plain text message.
    pub media: Option<&'static str>,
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
        media: message.media().as_ref().map(name_of),
    }
}

fn name_of(media: &Media) -> &'static str {
    match media {
        Media::Photo(_) => "photo",
        Media::Document(_) => "file",
        Media::Sticker(_) => "sticker",
        Media::Contact(_) => "contact",
        Media::Poll(_) => "poll",
        Media::Geo(_) | Media::GeoLive(_) | Media::Venue(_) => "location",
        Media::Dice(_) => "dice",
        Media::WebPage(_) => "link",
        // The enum is open ended, and a new kind should not read as text.
        _ => "attachment",
    }
}
