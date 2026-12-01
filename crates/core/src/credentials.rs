//! The api_id and api_hash this installation connects with.
//!
//! Telegram hands these out per application, so there is one pair for the whole
//! app rather than one per account.

use sqlx::Row;
use zeroize::Zeroizing;

use crate::storage::{Storage, StorageError};
use crate::vault::{Vault, VaultError};

const CONTEXT: &[u8] = b"kite/credentials/api_hash";

#[derive(Debug, thiserror::Error)]
pub enum CredentialsError {
    #[error("no api credentials have been set")]
    Missing,
    #[error("the api_id must be a positive number")]
    BadApiId,
    #[error("the api_hash is not 32 hex characters")]
    BadApiHash,
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Vault(#[from] VaultError),
}

/// What my.telegram.org gives out.
#[derive(Clone)]
pub struct ApiCredentials {
    pub api_id: i32,
    pub api_hash: Zeroizing<String>,
}

impl std::fmt::Debug for ApiCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ApiCredentials {{ api_id: {} }}", self.api_id)
    }
}

/// The credentials row. Obtained from [`Storage::credentials`].
pub struct Credentials<'a> {
    storage: &'a Storage,
}

impl<'a> Credentials<'a> {
    pub(crate) fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    pub async fn exist(&self) -> Result<bool, CredentialsError> {
        let found: Option<i64> = sqlx::query("SELECT id FROM credentials WHERE id = 1")
            .fetch_optional(self.storage.pool())
            .await?
            .map(|row| row.try_get("id"))
            .transpose()?;

        Ok(found.is_some())
    }

    pub async fn get(&self, vault: &Vault) -> Result<ApiCredentials, CredentialsError> {
        let row = sqlx::query("SELECT api_id, api_hash FROM credentials WHERE id = 1")
            .fetch_optional(self.storage.pool())
            .await?
            .ok_or(CredentialsError::Missing)?;

        let sealed: Vec<u8> = row.try_get("api_hash")?;
        let opened = vault.open(CONTEXT, &sealed)?;

        Ok(ApiCredentials {
            api_id: row.try_get("api_id")?,
            // Hex from my.telegram.org is always valid utf8, and a tampered
            // row fails to decrypt before it gets here.
            api_hash: Zeroizing::new(String::from_utf8_lossy(opened.as_slice()).into_owned()),
        })
    }

    /// Replaces whatever was there. Changing the pair does not invalidate the
    /// sessions already signed in with the old one.
    pub async fn set(
        &self,
        vault: &Vault,
        api_id: i32,
        api_hash: &str,
    ) -> Result<(), CredentialsError> {
        if api_id <= 0 {
            return Err(CredentialsError::BadApiId);
        }

        let api_hash = api_hash.trim();
        if api_hash.len() != 32 || !api_hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(CredentialsError::BadApiHash);
        }

        let sealed = vault.seal(CONTEXT, api_hash.as_bytes())?;

        sqlx::query(
            "INSERT INTO credentials (id, api_id, api_hash, updated_at)
             VALUES (1, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE
             SET api_id = excluded.api_id,
                 api_hash = excluded.api_hash,
                 updated_at = excluded.updated_at",
        )
        .bind(api_id)
        .bind(sealed)
        .bind(now())
        .execute(self.storage.pool())
        .await?;

        Ok(())
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;

    const HASH: &str = "0123456789abcdef0123456789abcdef";

    async fn fixture() -> (Storage, Vault) {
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
        (storage, vault)
    }

    #[tokio::test]
    async fn nothing_is_set_on_a_fresh_database() {
        let (storage, vault) = fixture().await;

        assert!(!storage.credentials().exist().await.unwrap());
        assert!(matches!(
            storage.credentials().get(&vault).await,
            Err(CredentialsError::Missing)
        ));
    }

    #[tokio::test]
    async fn what_was_set_comes_back() {
        let (storage, vault) = fixture().await;
        storage
            .credentials()
            .set(&vault, 123456, HASH)
            .await
            .unwrap();

        let stored = storage.credentials().get(&vault).await.unwrap();
        assert_eq!(stored.api_id, 123456);
        assert_eq!(stored.api_hash.as_str(), HASH);
        assert!(storage.credentials().exist().await.unwrap());
    }

    #[tokio::test]
    async fn setting_them_again_replaces_the_pair() {
        let (storage, vault) = fixture().await;
        let credentials = storage.credentials();
        credentials.set(&vault, 123456, HASH).await.unwrap();
        credentials
            .set(&vault, 654321, "fedcba9876543210fedcba9876543210")
            .await
            .unwrap();

        let stored = credentials.get(&vault).await.unwrap();
        assert_eq!(stored.api_id, 654321);
        assert_eq!(stored.api_hash.as_str(), "fedcba9876543210fedcba9876543210");
    }

    #[tokio::test]
    async fn the_api_hash_is_not_stored_in_the_clear() {
        let (storage, vault) = fixture().await;
        storage
            .credentials()
            .set(&vault, 123456, HASH)
            .await
            .unwrap();

        let sealed: Vec<u8> = sqlx::query("SELECT api_hash FROM credentials WHERE id = 1")
            .fetch_one(storage.pool())
            .await
            .unwrap()
            .try_get("api_hash")
            .unwrap();

        assert!(!sealed.windows(8).any(|w| w == b"01234567"));
    }

    #[tokio::test]
    async fn a_pair_that_cannot_be_real_is_refused() {
        let (storage, vault) = fixture().await;
        let credentials = storage.credentials();

        assert!(matches!(
            credentials.set(&vault, 0, HASH).await,
            Err(CredentialsError::BadApiId)
        ));
        assert!(matches!(
            credentials.set(&vault, 123456, "too short").await,
            Err(CredentialsError::BadApiHash)
        ));
        assert!(matches!(
            credentials
                .set(&vault, 123456, "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz")
                .await,
            Err(CredentialsError::BadApiHash)
        ));
    }

    #[tokio::test]
    async fn another_vault_cannot_open_them() {
        let (storage, vault) = fixture().await;
        storage
            .credentials()
            .set(&vault, 123456, HASH)
            .await
            .unwrap();

        let other = Vault::create_with(
            "another password",
            KdfParams {
                memory_kib: 8,
                iterations: 1,
                parallelism: 1,
            },
        )
        .unwrap()
        .0;

        assert!(matches!(
            storage.credentials().get(&other).await,
            Err(CredentialsError::Vault(VaultError::Decrypt))
        ));
    }
}
