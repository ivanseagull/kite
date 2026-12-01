//! Connecting an account to Telegram.
//!
//! One connection per account, each with its own session and its own proxy.
//! Nothing here signs in, it only sets up the pipe that signing in uses.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use grammers_client::Client;
use grammers_client::sender::{AutoSleep, ConnectionParams, SenderPool};
use grammers_session::updates::UpdatesLike;
use tokio::sync::mpsc::Receiver;
use tokio::task::JoinHandle;

use crate::VERSION;
use crate::proxy::Proxy;
use crate::session::VaultSession;

/// Flood waits shorter than this are slept through inside the request.
/// Anything longer belongs to the task engine, which can put the work back in
/// the queue instead of holding a connection open doing nothing.
const INLINE_FLOOD_WAIT: Duration = Duration::from_secs(30);

/// What an account needs to reach Telegram.
pub struct ConnectOptions {
    /// Application identifier from my.telegram.org. Not a secret on its own,
    /// unlike the api_hash that signing in also needs.
    pub api_id: i32,
    pub session: VaultSession,
    pub proxy: Option<Proxy>,
}

/// A live connection for one account.
///
/// Sockets are opened lazily on the first request, so building this is cheap
/// and does no network work.
pub struct Connection {
    client: Client,
    session: Arc<VaultSession>,
    updates: Option<Receiver<UpdatesLike>>,
    runner: JoinHandle<()>,
}

impl Connection {
    /// Starts the background task that owns the sockets and returns a handle
    /// to talk through.
    pub fn open(options: ConnectOptions) -> Self {
        let session = Arc::new(options.session);
        let pool = SenderPool::with_configuration(
            Arc::clone(&session),
            options.api_id,
            ConnectionParams {
                // The rest of the defaults report the real operating system
                // and locale, which is what an ordinary desktop client does.
                app_version: format!("Kite {VERSION}"),
                proxy_url: options.proxy.map(|proxy| proxy.url().to_owned()),
                retry_policy: Box::new(AutoSleep {
                    tries: NonZeroU32::MIN,
                    threshold: INLINE_FLOOD_WAIT,
                    io_errors_as_flood_of: Some(Duration::from_secs(1)),
                }),
                ..Default::default()
            },
        );

        Self {
            client: Client::new(pool.handle),
            session,
            updates: Some(pool.updates),
            runner: tokio::spawn(pool.runner.run()),
        }
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// The session behind this connection, to snapshot once it is worth
    /// storing. Shared with the background task, which writes datacenter
    /// details into it as it connects.
    pub fn session(&self) -> &VaultSession {
        &self.session
    }

    /// The stream of updates, available once. Taking it is how a caller says
    /// it intends to read them, and without a reader they are dropped.
    pub fn take_updates(&mut self) -> Option<Receiver<UpdatesLike>> {
        self.updates.take()
    }

    /// Closes the sockets and leaves the background task to notice. For when
    /// the connection is shared and cannot be consumed.
    pub fn disconnect(&self) {
        self.client.disconnect();
    }

    /// Closes the sockets and waits for the background task to finish.
    pub async fn close(self) {
        self.client.disconnect();
        let _ = self.runner.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::Session;

    fn options() -> ConnectOptions {
        ConnectOptions {
            api_id: 1,
            session: VaultSession::new(),
            proxy: None,
        }
    }

    #[tokio::test]
    async fn opening_a_connection_touches_no_socket() {
        let connection = Connection::open(options());
        assert!(connection.session().home_dc_id().unwrap() > 0);
        connection.close().await;
    }

    #[tokio::test]
    async fn a_proxy_is_accepted() {
        let connection = Connection::open(ConnectOptions {
            proxy: Some(Proxy::parse("socks5://127.0.0.1:9050").unwrap()),
            ..options()
        });
        connection.close().await;
    }

    #[tokio::test]
    async fn the_updates_stream_is_handed_out_once() {
        let mut connection = Connection::open(options());
        assert!(connection.take_updates().is_some());
        assert!(connection.take_updates().is_none());
        connection.close().await;
    }
}
