//! Putting a connection together for an account that is already stored.
//!
//! Three pieces have to meet: the account row for the proxy, the credentials
//! row for the api pair, and the vault for the session. Collecting them in one
//! place keeps the interface from having to know the order.

use crate::accounts::AccountError;
use crate::auth::SignIn;
use crate::client::{ConnectOptions, Connection};
use crate::credentials::{ApiCredentials, CredentialsError};
use crate::proxy::{Proxy, ProxyError};
use crate::session::{SessionError, VaultSession};
use crate::storage::Storage;
use crate::vault::Vault;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("this account has not signed in yet")]
    NotSignedIn,
    #[error(transparent)]
    Account(#[from] AccountError),
    #[error(transparent)]
    Credentials(#[from] CredentialsError),
    #[error(transparent)]
    Proxy(#[from] ProxyError),
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// A sign in attempt on a fresh session. Whatever session the account had is
/// left alone until the new one is stored.
pub async fn sign_in(storage: &Storage, vault: &Vault, id: i64) -> Result<SignIn, ConnectError> {
    let (connection, credentials) = open(storage, vault, id, VaultSession::new()).await?;
    Ok(SignIn::new(connection, &credentials.api_hash))
}

/// A connection on the session this account signed in with earlier.
pub async fn resume(storage: &Storage, vault: &Vault, id: i64) -> Result<Connection, ConnectError> {
    let stored = storage
        .accounts()
        .session(vault, id)
        .await?
        .ok_or(ConnectError::NotSignedIn)?;

    let (connection, _) = open(storage, vault, id, VaultSession::restore(&stored)?).await?;
    Ok(connection)
}

/// Seals the session a connection has reached. Called after signing in, and
/// again whenever Telegram has moved the account to another datacenter.
pub async fn store_session(
    storage: &Storage,
    vault: &Vault,
    id: i64,
    connection: &Connection,
) -> Result<(), ConnectError> {
    let snapshot = connection.session().snapshot()?;
    storage
        .accounts()
        .set_session(vault, id, &snapshot)
        .await
        .map_err(Into::into)
}

async fn open(
    storage: &Storage,
    vault: &Vault,
    id: i64,
    session: VaultSession,
) -> Result<(Connection, ApiCredentials), ConnectError> {
    let account = storage.accounts().get(id).await?;
    let credentials = storage.credentials().get(vault).await?;
    let proxy = account.proxy.as_deref().map(Proxy::parse).transpose()?;

    let connection = Connection::open(ConnectOptions {
        api_id: credentials.api_id,
        session,
        proxy,
    });

    Ok((connection, credentials))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::NewAccount;
    use crate::vault::KdfParams;

    async fn fixture() -> (Storage, Vault, i64) {
        let storage = Storage::open_in_memory().await.unwrap();
        let vault = storage
            .create_vault_with(
                "correct horse",
                KdfParams {
                    memory_kib: 8,
                    iterations: 1,
                    parallelism: 1,
                },
            )
            .await
            .unwrap();
        storage
            .credentials()
            .set(&vault, 123456, "0123456789abcdef0123456789abcdef")
            .await
            .unwrap();
        let account = storage
            .accounts()
            .add(NewAccount {
                label: "work".to_owned(),
                phone: "+16505550100".to_owned(),
                proxy: None,
            })
            .await
            .unwrap();

        (storage, vault, account.id)
    }

    #[tokio::test]
    async fn signing_in_starts_on_a_fresh_session() {
        let (storage, vault, id) = fixture().await;

        let attempt = sign_in(&storage, &vault, id).await.unwrap();
        attempt.cancel().await;
    }

    #[tokio::test]
    async fn an_account_that_never_signed_in_cannot_resume() {
        let (storage, vault, id) = fixture().await;

        assert!(matches!(
            resume(&storage, &vault, id).await,
            Err(ConnectError::NotSignedIn)
        ));
    }

    #[tokio::test]
    async fn a_stored_session_comes_back_as_a_connection() {
        let (storage, vault, id) = fixture().await;
        let attempt = sign_in(&storage, &vault, id).await.unwrap();
        attempt.cancel().await;

        // Stand in for a sign in, which the tests cannot reach without a
        // network: store a session the same way a finished one would be.
        let session = VaultSession::new();
        storage
            .accounts()
            .set_session(&vault, id, &session.snapshot().unwrap())
            .await
            .unwrap();

        let connection = resume(&storage, &vault, id).await.unwrap();
        connection.close().await;
    }

    #[tokio::test]
    async fn the_session_a_connection_reached_can_be_stored() {
        let (storage, vault, id) = fixture().await;
        let attempt = sign_in(&storage, &vault, id).await.unwrap();
        attempt.cancel().await;

        let connection = Connection::open(ConnectOptions {
            api_id: 123456,
            session: VaultSession::new(),
            proxy: None,
        });
        store_session(&storage, &vault, id, &connection)
            .await
            .unwrap();
        connection.close().await;

        assert!(storage.accounts().get(id).await.unwrap().has_session);
    }

    #[tokio::test]
    async fn a_proxy_that_does_not_parse_stops_before_connecting() {
        let (storage, vault, id) = fixture().await;
        storage
            .accounts()
            .set_proxy(id, Some("http://127.0.0.1:8080"))
            .await
            .unwrap();

        assert!(matches!(
            sign_in(&storage, &vault, id).await,
            Err(ConnectError::Proxy(_))
        ));
    }

    #[tokio::test]
    async fn an_account_that_is_not_there_says_so() {
        let (storage, vault, _) = fixture().await;

        assert!(matches!(
            sign_in(&storage, &vault, 404).await,
            Err(ConnectError::Account(AccountError::NotFound(404)))
        ));
    }
}
