//! Telegram accounts: what we store about them and how the secrets get in and
//! out.
//!
//! [`Account`] holds nothing secret, so listing accounts for the interface
//! cannot leak anything. The session blob comes out only through a call that
//! takes an unlocked [`Vault`].

use serde::{Deserialize, Serialize};
use sqlx::Row;
use zeroize::Zeroizing;

use crate::storage::{Storage, StorageError};
use crate::vault::{Vault, VaultError};

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("there is no account with id {0}")]
    NotFound(i64),
    #[error("an account named {0} is already added")]
    DuplicateLabel(String),
    #[error("the number {0} is already added")]
    DuplicatePhone(String),
    #[error("the label is empty")]
    EmptyLabel,
    #[error("{0} is not a phone number in international format")]
    BadPhone(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Vault(#[from] VaultError),
}

/// An account as the interface sees it. Carries no secret on purpose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    /// What the user calls this account. Unique, so it can be shown instead of
    /// the number.
    pub label: String,
    pub phone: String,
    /// SOCKS5 address this account connects through, if it has one.
    pub proxy: Option<String>,
    /// Whether a signed in session is stored. The session itself stays sealed.
    pub has_session: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// What has to be known before an account can be added.
#[derive(Debug, Clone)]
pub struct NewAccount {
    pub label: String,
    pub phone: String,
    pub proxy: Option<String>,
}

/// The accounts table. Obtained from [`Storage::accounts`].
pub struct Accounts<'a> {
    storage: &'a Storage,
}

impl<'a> Accounts<'a> {
    pub(crate) fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    /// Adds an account. The session is filled in later, once it actually
    /// signs in.
    pub async fn add(&self, new: NewAccount) -> Result<Account, AccountError> {
        let label = new.label.trim().to_owned();
        if label.is_empty() {
            return Err(AccountError::EmptyLabel);
        }
        let phone = normalise_phone(&new.phone)?;
        let at = now();

        let row = sqlx::query(
            "INSERT INTO accounts (label, phone, created_at, updated_at)
             VALUES (?, ?, ?, ?)
             RETURNING id",
        )
        .bind(&label)
        .bind(&phone)
        .bind(at)
        .bind(at)
        .fetch_one(self.storage.pool())
        .await
        .map_err(|e| duplicate(e, &label, &phone))?;

        let account = Account {
            id: row.try_get("id")?,
            label,
            phone,
            proxy: None,
            has_session: false,
            created_at: at,
            updated_at: at,
        };

        if let Some(proxy) = new.proxy {
            self.set_proxy(account.id, Some(&proxy)).await?;
            return self.get(account.id).await;
        }
        Ok(account)
    }

    /// Every account, oldest first, so the list does not reshuffle itself.
    pub async fn list(&self) -> Result<Vec<Account>, AccountError> {
        let rows = sqlx::query(
            "SELECT id, label, phone, proxy, session IS NOT NULL AS has_session,
                    created_at, updated_at
             FROM accounts
             ORDER BY id",
        )
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter().map(read_account).collect()
    }

    pub async fn get(&self, id: i64) -> Result<Account, AccountError> {
        let row = sqlx::query(
            "SELECT id, label, phone, proxy, session IS NOT NULL AS has_session,
                    created_at, updated_at
             FROM accounts
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(self.storage.pool())
        .await?
        .ok_or(AccountError::NotFound(id))?;

        read_account(&row)
    }

    pub async fn remove(&self, id: i64) -> Result<(), AccountError> {
        let deleted = sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(id)
            .execute(self.storage.pool())
            .await?
            .rows_affected();

        touched(deleted, id)
    }

    /// Points the account at a SOCKS5 proxy, or clears it with `None`.
    pub async fn set_proxy(&self, id: i64, proxy: Option<&str>) -> Result<(), AccountError> {
        let updated = sqlx::query("UPDATE accounts SET proxy = ?, updated_at = ? WHERE id = ?")
            .bind(proxy)
            .bind(now())
            .bind(id)
            .execute(self.storage.pool())
            .await?
            .rows_affected();

        touched(updated, id)
    }

    /// The stored session, or `None` if the account has not signed in.
    pub async fn session(
        &self,
        vault: &Vault,
        id: i64,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, AccountError> {
        let account = self.get(id).await?;
        let sealed: Option<Vec<u8>> = sqlx::query("SELECT session FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_one(self.storage.pool())
            .await?
            .try_get("session")?;

        match sealed {
            None => Ok(None),
            Some(sealed) => Ok(Some(
                vault.open(&context(&account.phone, "session"), &sealed)?,
            )),
        }
    }

    /// Stores the session produced by a successful sign in.
    pub async fn set_session(
        &self,
        vault: &Vault,
        id: i64,
        session: &[u8],
    ) -> Result<(), AccountError> {
        let account = self.get(id).await?;
        let sealed = vault.seal(&context(&account.phone, "session"), session)?;
        self.write_session(id, Some(sealed)).await
    }

    /// Forgets the session, which is what signing out comes down to.
    pub async fn clear_session(&self, id: i64) -> Result<(), AccountError> {
        self.write_session(id, None).await
    }

    async fn write_session(&self, id: i64, sealed: Option<Vec<u8>>) -> Result<(), AccountError> {
        let updated = sqlx::query("UPDATE accounts SET session = ?, updated_at = ? WHERE id = ?")
            .bind(sealed)
            .bind(now())
            .bind(id)
            .execute(self.storage.pool())
            .await?
            .rows_affected();

        touched(updated, id)
    }
}

/// An update that matched no row means the account is not there.
fn touched(rows: u64, id: i64) -> Result<(), AccountError> {
    match rows {
        0 => Err(AccountError::NotFound(id)),
        _ => Ok(()),
    }
}

fn read_account(row: &sqlx::sqlite::SqliteRow) -> Result<Account, AccountError> {
    Ok(Account {
        id: row.try_get("id")?,
        label: row.try_get("label")?,
        phone: row.try_get("phone")?,
        proxy: row.try_get("proxy")?,
        has_session: row.try_get::<i64, _>("has_session")? != 0,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Binds a sealed value to the row it belongs to, so swapping blobs between
/// accounts turns them into garbage instead of someone else's credentials.
fn context(phone: &str, field: &str) -> Vec<u8> {
    format!("kite/account/{phone}/{field}").into_bytes()
}

/// Accepts what people actually paste and settles on one shape, because the
/// same number written two ways would otherwise be two accounts.
fn normalise_phone(input: &str) -> Result<String, AccountError> {
    let digits: String = input.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 7 || digits.len() > 15 {
        return Err(AccountError::BadPhone(input.to_owned()));
    }
    Ok(format!("+{digits}"))
}

/// Turns a unique index violation into something the interface can show.
fn duplicate(error: sqlx::Error, label: &str, phone: &str) -> AccountError {
    let sqlx::Error::Database(ref db) = error else {
        return error.into();
    };
    if !db.is_unique_violation() {
        return error.into();
    }
    // SQLite names the column in the message and nowhere else.
    match db.message().contains("accounts.phone") {
        true => AccountError::DuplicatePhone(phone.to_owned()),
        false => AccountError::DuplicateLabel(label.to_owned()),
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

    fn test_params() -> KdfParams {
        KdfParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        }
    }

    async fn fixture() -> (Storage, Vault) {
        let storage = Storage::open_in_memory().await.unwrap();
        let vault = storage
            .create_vault_with("correct horse", test_params())
            .await
            .unwrap();
        (storage, vault)
    }

    fn new_account(label: &str, phone: &str) -> NewAccount {
        NewAccount {
            label: label.to_owned(),
            phone: phone.to_owned(),
            proxy: None,
        }
    }

    #[tokio::test]
    async fn an_added_account_shows_up_in_the_list() {
        let (storage, _) = fixture().await;
        let added = storage
            .accounts()
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();

        assert_eq!(
            storage.accounts().list().await.unwrap(),
            vec![added.clone()]
        );
        assert_eq!(added.label, "work");
        assert!(!added.has_session);
    }

    #[tokio::test]
    async fn a_secret_moved_to_another_account_does_not_open() {
        let (storage, vault) = fixture().await;
        let accounts = storage.accounts();
        let first = accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();
        let second = accounts
            .add(new_account("spare", "+16505550101"))
            .await
            .unwrap();
        accounts
            .set_session(&vault, first.id, b"mtproto session")
            .await
            .unwrap();

        sqlx::query(
            "UPDATE accounts SET session = (SELECT session FROM accounts WHERE id = ?)
             WHERE id = ?",
        )
        .bind(first.id)
        .bind(second.id)
        .execute(storage.pool())
        .await
        .unwrap();

        assert!(matches!(
            accounts.session(&vault, second.id).await,
            Err(AccountError::Vault(VaultError::Decrypt))
        ));
    }

    #[tokio::test]
    async fn the_same_label_is_refused() {
        let (storage, _) = fixture().await;
        let accounts = storage.accounts();
        accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();

        assert!(matches!(
            accounts.add(new_account("work", "+16505550101")).await,
            Err(AccountError::DuplicateLabel(_))
        ));
    }

    #[tokio::test]
    async fn the_same_number_is_refused_under_another_label() {
        let (storage, _) = fixture().await;
        let accounts = storage.accounts();
        accounts
            .add(new_account("work", "+1 650 555 0100"))
            .await
            .unwrap();

        assert!(matches!(
            accounts
                .add(new_account("spare", "+1 (650) 555-0100"))
                .await,
            Err(AccountError::DuplicatePhone(_))
        ));
    }

    #[tokio::test]
    async fn phone_numbers_are_stored_one_way() {
        let (storage, _) = fixture().await;
        let added = storage
            .accounts()
            .add(new_account("work", "+1 (650) 555-0100"))
            .await
            .unwrap();

        assert_eq!(added.phone, "+16505550100");
    }

    #[tokio::test]
    async fn something_that_is_not_a_number_is_refused() {
        let (storage, _) = fixture().await;

        assert!(matches!(
            storage.accounts().add(new_account("work", "650")).await,
            Err(AccountError::BadPhone(_))
        ));
    }

    #[tokio::test]
    async fn an_empty_label_is_refused() {
        let (storage, _) = fixture().await;

        assert!(matches!(
            storage
                .accounts()
                .add(new_account("   ", "+16505550100"))
                .await,
            Err(AccountError::EmptyLabel)
        ));
    }

    #[tokio::test]
    async fn a_session_is_stored_sealed_and_read_back() {
        let (storage, vault) = fixture().await;
        let accounts = storage.accounts();
        let added = accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();

        assert!(accounts.session(&vault, added.id).await.unwrap().is_none());

        accounts
            .set_session(&vault, added.id, b"mtproto session")
            .await
            .unwrap();

        let session = accounts.session(&vault, added.id).await.unwrap().unwrap();
        assert_eq!(session.as_slice(), b"mtproto session");
        assert!(accounts.get(added.id).await.unwrap().has_session);
    }

    #[tokio::test]
    async fn signing_out_forgets_the_session() {
        let (storage, vault) = fixture().await;
        let accounts = storage.accounts();
        let added = accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();
        accounts
            .set_session(&vault, added.id, b"mtproto session")
            .await
            .unwrap();

        accounts.clear_session(added.id).await.unwrap();

        assert!(accounts.session(&vault, added.id).await.unwrap().is_none());
        assert!(!accounts.get(added.id).await.unwrap().has_session);
    }

    #[tokio::test]
    async fn a_proxy_can_be_set_and_cleared() {
        let (storage, _) = fixture().await;
        let accounts = storage.accounts();
        let added = accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();

        accounts
            .set_proxy(added.id, Some("socks5://127.0.0.1:9050"))
            .await
            .unwrap();
        assert_eq!(
            accounts.get(added.id).await.unwrap().proxy.as_deref(),
            Some("socks5://127.0.0.1:9050")
        );

        accounts.set_proxy(added.id, None).await.unwrap();
        assert!(accounts.get(added.id).await.unwrap().proxy.is_none());
    }

    #[tokio::test]
    async fn a_removed_account_is_gone() {
        let (storage, _) = fixture().await;
        let accounts = storage.accounts();
        let added = accounts
            .add(new_account("work", "+16505550100"))
            .await
            .unwrap();

        accounts.remove(added.id).await.unwrap();

        assert!(matches!(
            accounts.get(added.id).await,
            Err(AccountError::NotFound(_))
        ));
        assert!(accounts.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn removing_an_account_twice_says_what_happened() {
        let (storage, _) = fixture().await;

        assert!(matches!(
            storage.accounts().remove(404).await,
            Err(AccountError::NotFound(404))
        ));
    }
}
