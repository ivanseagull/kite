//! Orders aimed at a whole group.
//!
//! A batch is not a task and never runs. Placing one reads the group and
//! writes an ordinary task for every account in it, so the scheduler carries
//! on picking work by account and knows nothing about any of this. Limits and
//! flood waits belong to the account, and a single row standing for twenty
//! accounts would have to carry twenty of each.
//!
//! The fan out happens once, at the moment the order is placed. Adding an
//! account to the group afterwards does not reach a batch already out, which
//! is what makes a batch something you can still reason about a day later.

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::groups::GroupError;
use crate::storage::{Storage, StorageError};
use crate::tasks::{Task, TaskError, read_task};

/// A batch row with its counts, ending in whatever the caller needs.
///
/// The counts come from the tasks themselves rather than from a column kept
/// up to date by hand, so they cannot drift away from what actually happened.
/// It is a macro and not a constant because sqlx only takes queries it can
/// see at compile time, and that is the point of the rule.
macro_rules! select_batch {
    ($tail:literal) => {
        concat!(
            "SELECT b.id, b.group_id, b.group_name, b.kind, b.payload, b.created_at,
                    COUNT(t.id) AS total,
                    COALESCE(SUM(t.state = 'queued'), 0) AS queued,
                    COALESCE(SUM(t.state = 'running'), 0) AS running,
                    COALESCE(SUM(t.state = 'done'), 0) AS done,
                    COALESCE(SUM(t.state = 'failed'), 0) AS failed,
                    COALESCE(SUM(t.state = 'cancelled'), 0) AS cancelled
             FROM batches b
             LEFT JOIN tasks t ON t.batch_id = b.id ",
            $tail
        )
    };
}

#[derive(Debug, thiserror::Error)]
pub enum BatchError {
    #[error("there is no batch with id {0}")]
    NotFound(i64),
    #[error("the task kind is empty")]
    EmptyKind,
    #[error("group {0} has no accounts in it")]
    EmptyGroup(i64),
    #[error(transparent)]
    Group(#[from] GroupError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// How the tasks of one batch are doing. Every task sits in exactly one of
/// these, so they add up to the total.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub total: i64,
    pub queued: i64,
    pub running: i64,
    pub done: i64,
    pub failed: i64,
    pub cancelled: i64,
}

impl Progress {
    /// What can still change.
    pub fn open(&self) -> i64 {
        self.queued + self.running
    }

    pub fn finished(&self) -> bool {
        self.open() == 0
    }
}

/// A batch as the interface sees it, counts included: every screen that lists
/// batches shows them, and asking per row would be a query each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub id: i64,
    /// None once the group it came from has been deleted.
    pub group_id: Option<i64>,
    pub group_name: String,
    pub kind: String,
    pub payload: String,
    pub created_at: i64,
    pub progress: Progress,
}

/// A group order waiting to be placed.
#[derive(Debug, Clone)]
pub struct NewBatch {
    pub group_id: i64,
    pub kind: String,
    pub payload: String,
}

/// The batches table. Obtained from [`Storage::batches`].
pub struct Batches<'a> {
    storage: &'a Storage,
}

impl<'a> Batches<'a> {
    pub(crate) fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    /// Places the order: one task per account in the group, all of it in one
    /// transaction so a failure halfway cannot leave half a batch queued.
    ///
    /// Every task is due at `at`. Spreading them out here would be guessing,
    /// because each account has its own queue and its own limits, and the
    /// scheduler already decides when that account may act next.
    pub async fn place(&self, new: NewBatch, at: i64) -> Result<Batch, BatchError> {
        let kind = new.kind.trim().to_owned();
        if kind.is_empty() {
            return Err(BatchError::EmptyKind);
        }

        let group = self.storage.groups().get(new.group_id).await?;
        let members = self.storage.groups().members(new.group_id).await?;
        // An order against nobody is a mistake worth hearing about, not a
        // batch of zero sitting in the list meaning nothing.
        if members.is_empty() {
            return Err(BatchError::EmptyGroup(new.group_id));
        }

        let mut tx = self.storage.pool().begin().await?;

        let row = sqlx::query(
            "INSERT INTO batches (group_id, group_name, kind, payload, created_at)
             VALUES (?, ?, ?, ?, ?)
             RETURNING id",
        )
        .bind(group.id)
        .bind(&group.name)
        .bind(&kind)
        .bind(&new.payload)
        .bind(at)
        .fetch_one(&mut *tx)
        .await?;
        let id: i64 = row.try_get("id")?;

        // Written here rather than through `Tasks::add`, which has no way to
        // join a transaction that is already open.
        for account_id in &members {
            sqlx::query(
                "INSERT INTO tasks
                     (account_id, kind, payload, state, attempts, run_after, batch_id,
                      created_at, updated_at)
                 VALUES (?, ?, ?, 'queued', 0, ?, ?, ?, ?)",
            )
            .bind(account_id)
            .bind(&kind)
            .bind(&new.payload)
            .bind(at)
            .bind(id)
            .bind(at)
            .bind(at)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;

        Ok(Batch {
            id,
            group_id: Some(group.id),
            group_name: group.name,
            kind,
            payload: new.payload,
            created_at: at,
            progress: Progress {
                total: members.len() as i64,
                queued: members.len() as i64,
                ..Progress::default()
            },
        })
    }

    /// Newest first, because the interface shows what was just placed.
    pub async fn list(&self, limit: i64) -> Result<Vec<Batch>, BatchError> {
        let rows = sqlx::query(select_batch!("GROUP BY b.id ORDER BY b.id DESC LIMIT ?"))
            .bind(limit)
            .fetch_all(self.storage.pool())
            .await?;

        rows.iter().map(read_batch).collect()
    }

    pub async fn get(&self, id: i64) -> Result<Batch, BatchError> {
        let row = sqlx::query(select_batch!("WHERE b.id = ? GROUP BY b.id"))
            .bind(id)
            .fetch_optional(self.storage.pool())
            .await?
            .ok_or(BatchError::NotFound(id))?;

        read_batch(&row)
    }

    /// The tasks the order turned into, in the order the accounts were read.
    pub async fn tasks(&self, id: i64) -> Result<Vec<Task>, BatchError> {
        self.require(id).await?;

        let rows = sqlx::query(
            "SELECT id, account_id, kind, payload, state, attempts, run_after, batch_id,
                    last_error, created_at, updated_at
             FROM tasks
             WHERE batch_id = ?
             ORDER BY id",
        )
        .bind(id)
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter()
            .map(|row| Ok(read_task(row)?))
            .collect::<Result<Vec<_>, BatchError>>()
    }

    /// Stops the rest of the order and says how many tasks it stopped.
    ///
    /// A task already running may still finish: it is in the air, and the
    /// runner writes its result when it lands. Cancelling reaches everything
    /// that has not started.
    pub async fn cancel(&self, id: i64, at: i64) -> Result<u64, BatchError> {
        self.require(id).await?;

        let stopped = sqlx::query(
            "UPDATE tasks
             SET state = 'cancelled', updated_at = ?
             WHERE batch_id = ? AND state IN ('queued', 'running')",
        )
        .bind(at)
        .bind(id)
        .execute(self.storage.pool())
        .await?
        .rows_affected();

        Ok(stopped)
    }

    async fn require(&self, id: i64) -> Result<(), BatchError> {
        let found: Option<i64> = sqlx::query("SELECT id FROM batches WHERE id = ?")
            .bind(id)
            .fetch_optional(self.storage.pool())
            .await?
            .map(|row| row.try_get("id"))
            .transpose()?;

        match found {
            None => Err(BatchError::NotFound(id)),
            Some(_) => Ok(()),
        }
    }
}

fn read_batch(row: &sqlx::sqlite::SqliteRow) -> Result<Batch, BatchError> {
    Ok(Batch {
        id: row.try_get("id")?,
        group_id: row.try_get("group_id")?,
        group_name: row.try_get("group_name")?,
        kind: row.try_get("kind")?,
        payload: row.try_get("payload")?,
        created_at: row.try_get("created_at")?,
        progress: Progress {
            total: row.try_get("total")?,
            queued: row.try_get("queued")?,
            running: row.try_get("running")?,
            done: row.try_get("done")?,
            failed: row.try_get("failed")?,
            cancelled: row.try_get("cancelled")?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::NewAccount;
    use crate::tasks::{TaskError, TaskState, now};

    /// A group with `count` accounts in it, and the account ids.
    async fn fixture(count: usize) -> (Storage, i64, Vec<i64>) {
        let storage = Storage::open_in_memory().await.unwrap();
        let group = storage.groups().create("warm up").await.unwrap();

        let mut ids = Vec::new();
        for n in 0..count {
            let account = storage
                .accounts()
                .add(NewAccount {
                    label: format!("account {n}"),
                    phone: format!("+1650555010{n}"),
                    proxy: None,
                })
                .await
                .unwrap();
            storage
                .groups()
                .add_account(group.id, account.id)
                .await
                .unwrap();
            ids.push(account.id);
        }

        (storage, group.id, ids)
    }

    fn order(group_id: i64) -> NewBatch {
        NewBatch {
            group_id,
            kind: "rename".to_owned(),
            payload: r#"{"name":"kite"}"#.to_owned(),
        }
    }

    #[tokio::test]
    async fn placing_an_order_queues_one_task_per_account() {
        let (storage, group, accounts) = fixture(3).await;

        let batch = storage.batches().place(order(group), now()).await.unwrap();

        assert_eq!(batch.progress.total, 3);
        assert_eq!(batch.progress.queued, 3);

        let queued: Vec<i64> = storage
            .batches()
            .tasks(batch.id)
            .await
            .unwrap()
            .iter()
            .map(|task| task.account_id)
            .collect();
        assert_eq!(queued, accounts);
    }

    #[tokio::test]
    async fn every_task_carries_the_batch_it_came_from() {
        let (storage, group, accounts) = fixture(2).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();

        let task = storage.tasks().list(accounts[0], 10).await.unwrap()[0].clone();
        assert_eq!(task.batch_id, Some(batch.id));
        assert_eq!(task.kind, "rename");
        assert_eq!(task.state, TaskState::Queued);
    }

    #[tokio::test]
    async fn a_task_placed_on_one_account_belongs_to_no_batch() {
        let (storage, _, accounts) = fixture(1).await;
        let task = storage
            .tasks()
            .add(
                crate::tasks::NewTask {
                    account_id: accounts[0],
                    kind: "rename".to_owned(),
                    payload: "{}".to_owned(),
                    run_after: None,
                },
                now(),
            )
            .await
            .unwrap();

        assert_eq!(task.batch_id, None);
        assert_eq!(storage.tasks().get(task.id).await.unwrap().batch_id, None);
    }

    #[tokio::test]
    async fn an_empty_group_is_refused() {
        let storage = Storage::open_in_memory().await.unwrap();
        let group = storage.groups().create("nobody").await.unwrap();

        assert!(matches!(
            storage.batches().place(order(group.id), now()).await,
            Err(BatchError::EmptyGroup(id)) if id == group.id
        ));
    }

    #[tokio::test]
    async fn an_order_against_a_missing_group_says_so() {
        let storage = Storage::open_in_memory().await.unwrap();

        assert!(matches!(
            storage.batches().place(order(404), now()).await,
            Err(BatchError::Group(GroupError::NotFound(404)))
        ));
    }

    #[tokio::test]
    async fn an_order_without_a_kind_is_refused() {
        let (storage, group, _) = fixture(2).await;
        let mut new = order(group);
        new.kind = "   ".to_owned();

        assert!(matches!(
            storage.batches().place(new, now()).await,
            Err(BatchError::EmptyKind)
        ));
    }

    #[tokio::test]
    async fn nothing_is_queued_when_the_order_is_refused() {
        let (storage, group, accounts) = fixture(2).await;
        let mut new = order(group);
        new.kind = String::new();

        assert!(storage.batches().place(new, now()).await.is_err());
        assert!(
            storage
                .tasks()
                .list(accounts[0], 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(storage.batches().list(10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn changing_the_group_afterwards_leaves_the_batch_alone() {
        let (storage, group, _) = fixture(2).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();

        let late = storage
            .accounts()
            .add(NewAccount {
                label: "late".to_owned(),
                phone: "+16505559999".to_owned(),
                proxy: None,
            })
            .await
            .unwrap();
        storage.groups().add_account(group, late.id).await.unwrap();

        assert_eq!(
            storage
                .batches()
                .get(batch.id)
                .await
                .unwrap()
                .progress
                .total,
            2
        );
        assert!(storage.tasks().list(late.id, 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn progress_follows_the_tasks() {
        let (storage, group, _) = fixture(3).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();
        let tasks = storage.batches().tasks(batch.id).await.unwrap();

        storage.tasks().succeed(tasks[0].id, now()).await.unwrap();
        storage
            .tasks()
            .fail(tasks[1].id, "no such chat", now())
            .await
            .unwrap();

        let progress = storage.batches().get(batch.id).await.unwrap().progress;
        assert_eq!(progress.total, 3);
        assert_eq!(progress.done, 1);
        assert_eq!(progress.failed, 1);
        assert_eq!(progress.queued, 1);
        assert_eq!(progress.open(), 1);
        assert!(!progress.finished());
    }

    #[tokio::test]
    async fn cancelling_stops_what_has_not_finished() {
        let (storage, group, _) = fixture(3).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();
        let tasks = storage.batches().tasks(batch.id).await.unwrap();
        storage.tasks().succeed(tasks[0].id, now()).await.unwrap();

        assert_eq!(storage.batches().cancel(batch.id, now()).await.unwrap(), 2);

        let progress = storage.batches().get(batch.id).await.unwrap().progress;
        assert_eq!(progress.done, 1);
        assert_eq!(progress.cancelled, 2);
        assert!(progress.finished());
    }

    #[tokio::test]
    async fn stopping_a_batch_reaches_a_task_already_in_the_air() {
        let (storage, group, _) = fixture(2).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();
        let tasks = storage.batches().tasks(batch.id).await.unwrap();
        storage
            .tasks()
            .claim(tasks[0].account_id, now())
            .await
            .unwrap();

        storage.batches().cancel(batch.id, now()).await.unwrap();

        assert!(matches!(
            storage.tasks().succeed(tasks[0].id, now()).await,
            Err(TaskError::Finished(_))
        ));
        assert_eq!(
            storage
                .batches()
                .get(batch.id)
                .await
                .unwrap()
                .progress
                .cancelled,
            2
        );
    }

    #[tokio::test]
    async fn cancelling_twice_stops_nothing_the_second_time() {
        let (storage, group, _) = fixture(2).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();

        assert_eq!(storage.batches().cancel(batch.id, now()).await.unwrap(), 2);
        assert_eq!(storage.batches().cancel(batch.id, now()).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn a_cancelled_task_is_no_longer_claimed() {
        let (storage, group, accounts) = fixture(1).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();
        storage.batches().cancel(batch.id, now()).await.unwrap();

        assert!(
            storage
                .tasks()
                .claim(accounts[0], now())
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn the_batch_keeps_the_name_the_group_had() {
        let (storage, group, _) = fixture(1).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();

        storage.groups().rename(group, "cold").await.unwrap();

        let stored = storage.batches().get(batch.id).await.unwrap();
        assert_eq!(stored.group_name, "warm up");
        assert_eq!(stored.group_id, Some(group));
    }

    #[tokio::test]
    async fn deleting_the_group_leaves_the_batch_standing() {
        let (storage, group, _) = fixture(2).await;
        let batch = storage.batches().place(order(group), now()).await.unwrap();

        storage.groups().remove(group).await.unwrap();

        let stored = storage.batches().get(batch.id).await.unwrap();
        assert_eq!(stored.group_id, None);
        assert_eq!(stored.group_name, "warm up");
        assert_eq!(stored.progress.total, 2);
    }

    #[tokio::test]
    async fn batches_are_listed_newest_first() {
        let (storage, group, _) = fixture(1).await;
        let first = storage.batches().place(order(group), now()).await.unwrap();
        let second = storage.batches().place(order(group), now()).await.unwrap();

        let ids: Vec<i64> = storage
            .batches()
            .list(10)
            .await
            .unwrap()
            .iter()
            .map(|batch| batch.id)
            .collect();
        assert_eq!(ids, vec![second.id, first.id]);
    }

    #[tokio::test]
    async fn asking_about_a_batch_that_is_not_there_says_so() {
        let storage = Storage::open_in_memory().await.unwrap();

        assert!(matches!(
            storage.batches().get(7).await,
            Err(BatchError::NotFound(7))
        ));
        assert!(matches!(
            storage.batches().cancel(7, now()).await,
            Err(BatchError::NotFound(7))
        ));
    }
}
