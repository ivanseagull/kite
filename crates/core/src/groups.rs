//! Groups of accounts, and which account sits in which.
//!
//! A group carries no secret and no behaviour of its own. It exists so that a
//! task can be aimed at a set of accounts instead of one, and so the list can
//! be narrowed to the accounts someone is actually working on.

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::storage::{Storage, StorageError};

#[derive(Debug, thiserror::Error)]
pub enum GroupError {
    #[error("there is no group with id {0}")]
    NotFound(i64),
    #[error("a group named {0} already exists")]
    DuplicateName(String),
    #[error("the name is empty")]
    EmptyName,
    #[error("there is no account with id {0}")]
    NoSuchAccount(i64),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// A group as the interface sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: i64,
    pub name: String,
    /// How many accounts are in it. Counted here because every screen that
    /// lists groups shows it, and asking per row would be a query each.
    pub accounts: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The groups table. Obtained from [`Storage::groups`].
pub struct Groups<'a> {
    storage: &'a Storage,
}

impl<'a> Groups<'a> {
    pub(crate) fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    pub async fn create(&self, name: &str) -> Result<Group, GroupError> {
        let name = clean(name)?;
        let at = now();

        let row = sqlx::query(
            "INSERT INTO groups (name, created_at, updated_at)
             VALUES (?, ?, ?)
             RETURNING id",
        )
        .bind(&name)
        .bind(at)
        .bind(at)
        .fetch_one(self.storage.pool())
        .await
        .map_err(|e| duplicate(e, &name))?;

        Ok(Group {
            id: row.try_get("id")?,
            name,
            accounts: 0,
            created_at: at,
            updated_at: at,
        })
    }

    /// Every group, oldest first, to match how accounts are listed.
    pub async fn list(&self) -> Result<Vec<Group>, GroupError> {
        let rows = sqlx::query(
            "SELECT g.id, g.name, g.created_at, g.updated_at,
                    COUNT(ag.account_id) AS accounts
             FROM groups g
             LEFT JOIN account_groups ag ON ag.group_id = g.id
             GROUP BY g.id
             ORDER BY g.id",
        )
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter().map(read_group).collect()
    }

    pub async fn get(&self, id: i64) -> Result<Group, GroupError> {
        let row = sqlx::query(
            "SELECT g.id, g.name, g.created_at, g.updated_at,
                    COUNT(ag.account_id) AS accounts
             FROM groups g
             LEFT JOIN account_groups ag ON ag.group_id = g.id
             WHERE g.id = ?
             GROUP BY g.id",
        )
        .bind(id)
        .fetch_optional(self.storage.pool())
        .await?
        .ok_or(GroupError::NotFound(id))?;

        read_group(&row)
    }

    pub async fn rename(&self, id: i64, name: &str) -> Result<(), GroupError> {
        let name = clean(name)?;

        let updated = sqlx::query("UPDATE groups SET name = ?, updated_at = ? WHERE id = ?")
            .bind(&name)
            .bind(now())
            .bind(id)
            .execute(self.storage.pool())
            .await
            .map_err(|e| duplicate(e, &name))?
            .rows_affected();

        touched(updated, id)
    }

    /// Removes the group. The accounts in it are untouched, only the
    /// membership rows go, which the foreign key handles.
    pub async fn remove(&self, id: i64) -> Result<(), GroupError> {
        let deleted = sqlx::query("DELETE FROM groups WHERE id = ?")
            .bind(id)
            .execute(self.storage.pool())
            .await?
            .rows_affected();

        touched(deleted, id)
    }

    /// Puts an account in the group. Doing it twice changes nothing.
    pub async fn add_account(&self, group_id: i64, account_id: i64) -> Result<(), GroupError> {
        self.require(group_id).await?;

        sqlx::query(
            "INSERT INTO account_groups (account_id, group_id, added_at)
             VALUES (?, ?, ?)
             ON CONFLICT (account_id, group_id) DO NOTHING",
        )
        .bind(account_id)
        .bind(group_id)
        .bind(now())
        .execute(self.storage.pool())
        .await
        .map_err(|e| missing_account(e, account_id))?;

        Ok(())
    }

    /// Takes an account out. An account that was not in it is not an error:
    /// the caller wanted it gone and it is gone.
    pub async fn remove_account(&self, group_id: i64, account_id: i64) -> Result<(), GroupError> {
        self.require(group_id).await?;

        sqlx::query("DELETE FROM account_groups WHERE group_id = ? AND account_id = ?")
            .bind(group_id)
            .bind(account_id)
            .execute(self.storage.pool())
            .await?;

        Ok(())
    }

    /// Replaces the whole membership in one go, which is what a screen with
    /// checkboxes needs. All of it or none of it, so a failure halfway cannot
    /// leave the group half emptied.
    pub async fn set_accounts(&self, group_id: i64, account_ids: &[i64]) -> Result<(), GroupError> {
        self.require(group_id).await?;
        let at = now();

        let mut tx = self.storage.pool().begin().await?;

        sqlx::query("DELETE FROM account_groups WHERE group_id = ?")
            .bind(group_id)
            .execute(&mut *tx)
            .await?;

        for &account_id in account_ids {
            sqlx::query(
                "INSERT INTO account_groups (account_id, group_id, added_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT (account_id, group_id) DO NOTHING",
            )
            .bind(account_id)
            .bind(group_id)
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(|e| missing_account(e, account_id))?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// The accounts in the group, oldest account first. This is what a group
    /// task reads to fan itself out.
    pub async fn members(&self, group_id: i64) -> Result<Vec<i64>, GroupError> {
        self.require(group_id).await?;

        let rows = sqlx::query(
            "SELECT account_id
             FROM account_groups
             WHERE group_id = ?
             ORDER BY account_id",
        )
        .bind(group_id)
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter().map(|r| Ok(r.try_get("account_id")?)).collect()
    }

    /// The groups one account belongs to.
    pub async fn of_account(&self, account_id: i64) -> Result<Vec<Group>, GroupError> {
        let rows = sqlx::query(
            "SELECT g.id, g.name, g.created_at, g.updated_at,
                    COUNT(all_members.account_id) AS accounts
             FROM groups g
             JOIN account_groups mine ON mine.group_id = g.id AND mine.account_id = ?
             LEFT JOIN account_groups all_members ON all_members.group_id = g.id
             GROUP BY g.id
             ORDER BY g.id",
        )
        .bind(account_id)
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter().map(read_group).collect()
    }

    /// Acting on a group that is not there should say so, rather than quietly
    /// doing nothing to no rows.
    async fn require(&self, id: i64) -> Result<(), GroupError> {
        let found: Option<i64> = sqlx::query("SELECT id FROM groups WHERE id = ?")
            .bind(id)
            .fetch_optional(self.storage.pool())
            .await?
            .map(|row| row.try_get("id"))
            .transpose()?;

        match found {
            None => Err(GroupError::NotFound(id)),
            Some(_) => Ok(()),
        }
    }
}

fn touched(rows: u64, id: i64) -> Result<(), GroupError> {
    match rows {
        0 => Err(GroupError::NotFound(id)),
        _ => Ok(()),
    }
}

fn read_group(row: &sqlx::sqlite::SqliteRow) -> Result<Group, GroupError> {
    Ok(Group {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        accounts: row.try_get("accounts")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn clean(name: &str) -> Result<String, GroupError> {
    let name = name.trim().to_owned();
    match name.is_empty() {
        true => Err(GroupError::EmptyName),
        false => Ok(name),
    }
}

fn duplicate(error: sqlx::Error, name: &str) -> GroupError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            GroupError::DuplicateName(name.to_owned())
        }
        _ => error.into(),
    }
}

/// The only foreign key on the way in points at accounts, so a violation
/// means the account id was made up.
fn missing_account(error: sqlx::Error, account_id: i64) -> GroupError {
    match &error {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            GroupError::NoSuchAccount(account_id)
        }
        _ => error.into(),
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
    use crate::accounts::NewAccount;
    use crate::vault::KdfParams;

    fn test_params() -> KdfParams {
        KdfParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        }
    }

    async fn fixture() -> Storage {
        let storage = Storage::open_in_memory().await.unwrap();
        storage
            .create_vault_with("correct horse", test_params())
            .await
            .unwrap();
        storage
    }

    async fn account(storage: &Storage, label: &str, phone: &str) -> i64 {
        storage
            .accounts()
            .add(NewAccount {
                label: label.to_owned(),
                phone: phone.to_owned(),
                proxy: None,
            })
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn a_created_group_shows_up_empty() {
        let storage = fixture().await;
        let created = storage.groups().create("warm").await.unwrap();

        assert_eq!(created.name, "warm");
        assert_eq!(created.accounts, 0);
        assert_eq!(storage.groups().list().await.unwrap(), vec![created]);
    }

    #[tokio::test]
    async fn names_are_trimmed_and_cannot_be_empty() {
        let storage = fixture().await;

        assert_eq!(
            storage.groups().create("  warm  ").await.unwrap().name,
            "warm"
        );
        assert!(matches!(
            storage.groups().create("   ").await,
            Err(GroupError::EmptyName)
        ));
    }

    #[tokio::test]
    async fn two_groups_cannot_share_a_name() {
        let storage = fixture().await;
        storage.groups().create("warm").await.unwrap();

        assert!(matches!(
            storage.groups().create("warm").await,
            Err(GroupError::DuplicateName(name)) if name == "warm"
        ));
    }

    #[tokio::test]
    async fn an_account_can_sit_in_several_groups() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;
        let old = storage.groups().create("old").await.unwrap().id;

        storage.groups().add_account(warm, account).await.unwrap();
        storage.groups().add_account(old, account).await.unwrap();

        let names: Vec<String> = storage
            .groups()
            .of_account(account)
            .await
            .unwrap()
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(names, vec!["warm", "old"]);
    }

    #[tokio::test]
    async fn adding_the_same_account_twice_changes_nothing() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;

        storage.groups().add_account(warm, account).await.unwrap();
        storage.groups().add_account(warm, account).await.unwrap();

        assert_eq!(storage.groups().members(warm).await.unwrap(), vec![account]);
        assert_eq!(storage.groups().get(warm).await.unwrap().accounts, 1);
    }

    #[tokio::test]
    async fn an_account_that_does_not_exist_is_rejected() {
        let storage = fixture().await;
        let warm = storage.groups().create("warm").await.unwrap().id;

        assert!(matches!(
            storage.groups().add_account(warm, 404).await,
            Err(GroupError::NoSuchAccount(404))
        ));
    }

    #[tokio::test]
    async fn acting_on_a_missing_group_says_so() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;

        assert!(matches!(
            storage.groups().add_account(404, account).await,
            Err(GroupError::NotFound(404))
        ));
        assert!(matches!(
            storage.groups().members(404).await,
            Err(GroupError::NotFound(404))
        ));
        assert!(matches!(
            storage.groups().rename(404, "new").await,
            Err(GroupError::NotFound(404))
        ));
        assert!(matches!(
            storage.groups().remove(404).await,
            Err(GroupError::NotFound(404))
        ));
    }

    #[tokio::test]
    async fn removing_an_account_that_was_not_in_the_group_is_fine() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;

        storage
            .groups()
            .remove_account(warm, account)
            .await
            .unwrap();
        assert!(storage.groups().members(warm).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn setting_the_membership_replaces_what_was_there() {
        let storage = fixture().await;
        let first = account(&storage, "first", "+16505550100").await;
        let second = account(&storage, "second", "+16505550101").await;
        let third = account(&storage, "third", "+16505550102").await;
        let warm = storage.groups().create("warm").await.unwrap().id;

        storage
            .groups()
            .set_accounts(warm, &[first, second])
            .await
            .unwrap();
        storage
            .groups()
            .set_accounts(warm, &[second, third])
            .await
            .unwrap();

        assert_eq!(
            storage.groups().members(warm).await.unwrap(),
            vec![second, third]
        );
    }

    #[tokio::test]
    async fn a_rejected_membership_leaves_the_old_one_alone() {
        let storage = fixture().await;
        let first = account(&storage, "first", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;
        storage.groups().set_accounts(warm, &[first]).await.unwrap();

        assert!(matches!(
            storage.groups().set_accounts(warm, &[first, 404]).await,
            Err(GroupError::NoSuchAccount(404))
        ));
        assert_eq!(storage.groups().members(warm).await.unwrap(), vec![first]);
    }

    #[tokio::test]
    async fn deleting_an_account_takes_it_out_of_its_groups() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;
        storage.groups().add_account(warm, account).await.unwrap();

        storage.accounts().remove(account).await.unwrap();

        assert!(storage.groups().members(warm).await.unwrap().is_empty());
        assert_eq!(storage.groups().get(warm).await.unwrap().accounts, 0);
    }

    #[tokio::test]
    async fn deleting_a_group_leaves_the_accounts_alone() {
        let storage = fixture().await;
        let account = account(&storage, "work", "+16505550100").await;
        let warm = storage.groups().create("warm").await.unwrap().id;
        storage.groups().add_account(warm, account).await.unwrap();

        storage.groups().remove(warm).await.unwrap();

        assert_eq!(storage.accounts().list().await.unwrap().len(), 1);
        assert!(
            storage
                .groups()
                .of_account(account)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn renaming_cannot_collide_with_another_group() {
        let storage = fixture().await;
        let warm = storage.groups().create("warm").await.unwrap().id;
        storage.groups().create("old").await.unwrap();

        assert!(matches!(
            storage.groups().rename(warm, "old").await,
            Err(GroupError::DuplicateName(name)) if name == "old"
        ));
        assert_eq!(storage.groups().get(warm).await.unwrap().name, "warm");
    }
}
