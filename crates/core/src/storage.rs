//! The SQLite database and the migrations that shape it.
//!
//! Everything persistent goes through here. The vault header lives in this
//! file too, so opening the app is one question: is there a vault, and does
//! this password open it.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

use crate::accounts::Accounts;
use crate::batches::Batches;
use crate::credentials::Credentials;
use crate::groups::Groups;
use crate::tasks::Tasks;
use crate::vault::{KdfParams, Vault, VaultError, VaultHeader};

static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error("this database already holds a vault")]
    AlreadyInitialised,
    #[error("this database holds no vault yet")]
    NotInitialised,
    #[error("the vault row is damaged: {0}")]
    Corrupt(&'static str),
}

/// An open database with its migrations applied.
#[derive(Debug, Clone)]
pub struct Storage {
    pool: SqlitePool,
}

impl Storage {
    /// Opens the database at `path`, creating it if it is not there yet.
    pub async fn open(path: &Path) -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            // The app writes from the interface while tasks run in the
            // background, and WAL is what keeps those two off each other.
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        Self::connect(SqlitePoolOptions::new().max_connections(4), options).await
    }

    /// A throwaway database that never touches the disk. Used by tests.
    pub async fn open_in_memory() -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .in_memory(true)
            .foreign_keys(true);

        // A second connection would get its own empty database, so there is
        // exactly one.
        Self::connect(SqlitePoolOptions::new().max_connections(1), options).await
    }

    async fn connect(
        pool: SqlitePoolOptions,
        options: SqliteConnectOptions,
    ) -> Result<Self, StorageError> {
        let pool = pool.connect_with(options).await?;
        MIGRATIONS.run(&pool).await?;
        Ok(Self { pool })
    }

    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Waits for in flight queries to finish. Skipping it loses nothing that
    /// was already committed, WAL replays the rest on the next open.
    pub async fn close(self) {
        self.pool.close().await;
    }

    /// The accounts table, as something you can query.
    pub fn accounts(&self) -> Accounts<'_> {
        Accounts::new(self)
    }

    /// Orders placed against a whole group.
    pub fn batches(&self) -> Batches<'_> {
        Batches::new(self)
    }

    pub fn credentials(&self) -> Credentials<'_> {
        Credentials::new(self)
    }

    /// The groups accounts are organised into.
    pub fn groups(&self) -> Groups<'_> {
        Groups::new(self)
    }

    pub fn tasks(&self) -> Tasks<'_> {
        Tasks::new(self)
    }

    /// Whether a master password has been set on this database.
    pub async fn has_vault(&self) -> Result<bool, StorageError> {
        Ok(self.read_header().await?.is_some())
    }

    /// Sets the master password and returns the vault already unlocked.
    pub async fn create_vault(&self, password: &str) -> Result<Vault, StorageError> {
        self.create_vault_with(password, KdfParams::default()).await
    }

    /// Same, with explicit cost. Tests use it to stay fast.
    pub async fn create_vault_with(
        &self,
        password: &str,
        params: KdfParams,
    ) -> Result<Vault, StorageError> {
        if self.has_vault().await? {
            return Err(StorageError::AlreadyInitialised);
        }
        let (vault, header) = Vault::create_with(password, params)?;
        self.write_header(&header).await?;
        Ok(vault)
    }

    /// Opens the vault, or reports why it did not open.
    pub async fn unlock(&self, password: &str) -> Result<Vault, StorageError> {
        let header = self
            .read_header()
            .await?
            .ok_or(StorageError::NotInitialised)?;
        Ok(Vault::unlock(password, &header)?)
    }

    async fn read_header(&self) -> Result<Option<VaultHeader>, StorageError> {
        let row = sqlx::query(
            "SELECT salt, memory_kib, iterations, parallelism, verifier FROM vault WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let salt: Vec<u8> = row.try_get("salt")?;
        let verifier: Vec<u8> = row.try_get("verifier")?;

        Ok(Some(VaultHeader {
            salt: salt
                .try_into()
                .map_err(|_| StorageError::Corrupt("the salt is the wrong length"))?,
            params: KdfParams {
                memory_kib: row.try_get::<i64, _>("memory_kib")? as u32,
                iterations: row.try_get::<i64, _>("iterations")? as u32,
                parallelism: row.try_get::<i64, _>("parallelism")? as u32,
            },
            verifier: verifier
                .try_into()
                .map_err(|_| StorageError::Corrupt("the verifier is the wrong length"))?,
        }))
    }

    async fn write_header(&self, header: &VaultHeader) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO vault (id, salt, memory_kib, iterations, parallelism, verifier, created_at)
             VALUES (1, ?, ?, ?, ?, ?, ?)",
        )
        .bind(header.salt.as_slice())
        .bind(header.params.memory_kib as i64)
        .bind(header.params.iterations as i64)
        .bind(header.params.parallelism as i64)
        .bind(header.verifier.as_slice())
        .bind(now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Seconds since the epoch. A clock set before 1970 reads as 0 rather than
/// failing, since nothing here depends on the value being right.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cheapest Argon2 accepts. The real cost would add half a second to
    /// every test and prove nothing.
    fn test_params() -> KdfParams {
        KdfParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        }
    }

    async fn storage() -> Storage {
        Storage::open_in_memory().await.unwrap()
    }

    #[tokio::test]
    async fn a_fresh_database_has_no_vault() {
        assert!(!storage().await.has_vault().await.unwrap());
    }

    #[tokio::test]
    async fn the_vault_opens_with_the_password_it_was_created_with() {
        let storage = storage().await;
        let created = storage
            .create_vault_with("correct horse", test_params())
            .await
            .unwrap();
        let sealed = created.seal(b"session", b"payload").unwrap();

        let unlocked = storage.unlock("correct horse").await.unwrap();
        assert_eq!(
            unlocked.open(b"session", &sealed).unwrap().as_slice(),
            b"payload"
        );
    }

    #[tokio::test]
    async fn a_wrong_password_is_rejected() {
        let storage = storage().await;
        storage
            .create_vault_with("correct horse", test_params())
            .await
            .unwrap();

        assert!(matches!(
            storage.unlock("correct hose").await,
            Err(StorageError::Vault(VaultError::WrongPassword))
        ));
    }

    #[tokio::test]
    async fn the_master_password_cannot_be_set_twice() {
        let storage = storage().await;
        storage
            .create_vault_with("first", test_params())
            .await
            .unwrap();

        assert!(matches!(
            storage.create_vault_with("second", test_params()).await,
            Err(StorageError::AlreadyInitialised)
        ));
    }

    #[tokio::test]
    async fn unlocking_before_the_vault_exists_says_so() {
        assert!(matches!(
            storage().await.unlock("anything").await,
            Err(StorageError::NotInitialised)
        ));
    }

    #[tokio::test]
    async fn the_vault_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kite.db");

        let first = Storage::open(&path).await.unwrap();
        let vault = first
            .create_vault_with("correct horse", test_params())
            .await
            .unwrap();
        let sealed = vault.seal(b"session", b"payload").unwrap();
        first.close().await;

        let second = Storage::open(&path).await.unwrap();
        let vault = second.unlock("correct horse").await.unwrap();
        assert_eq!(
            vault.open(b"session", &sealed).unwrap().as_slice(),
            b"payload"
        );
    }

    #[tokio::test]
    async fn migrations_do_not_run_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kite.db");

        Storage::open(&path).await.unwrap().close().await;
        Storage::open(&path).await.unwrap().close().await;
    }
}
