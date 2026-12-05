//! The queue of work waiting on each account.
//!
//! Nothing here runs anything. This is the ledger the scheduler reads from and
//! writes back to, kept on disk so a restart picks up where it stopped.
//!
//! The clock is an argument everywhere. The queue never reads it, so one pass
//! of the scheduler sees a single moment and tests see whatever they pick.

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::storage::{Storage, StorageError};

#[derive(Debug, thiserror::Error)]
pub enum TaskError {
    #[error("there is no task with id {0}")]
    NotFound(i64),
    #[error("task {0} has already finished")]
    Finished(i64),
    #[error("the task kind is empty")]
    EmptyKind,
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl TaskState {
    /// Whether the task can still change. A finished task is history.
    pub fn open(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            // A row written by a newer version reads as failed rather than
            // as something that is still waiting to run.
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    pub account_id: i64,
    pub kind: String,
    pub payload: String,
    pub state: TaskState,
    pub attempts: i64,
    pub run_after: i64,
    /// The group order this came from, when it came from one.
    pub batch_id: Option<i64>,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewTask {
    pub account_id: i64,
    pub kind: String,
    pub payload: String,
    /// Hold it back until this moment. Now, when nothing says otherwise.
    pub run_after: Option<i64>,
}

/// The task table. Obtained from [`Storage::tasks`].
pub struct Tasks<'a> {
    storage: &'a Storage,
}

impl<'a> Tasks<'a> {
    pub(crate) fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    pub async fn add(&self, new: NewTask, at: i64) -> Result<Task, TaskError> {
        let kind = new.kind.trim().to_owned();
        if kind.is_empty() {
            return Err(TaskError::EmptyKind);
        }

        let row = sqlx::query(
            "INSERT INTO tasks
                 (account_id, kind, payload, state, attempts, run_after, created_at, updated_at)
             VALUES (?, ?, ?, 'queued', 0, ?, ?, ?)
             RETURNING id",
        )
        .bind(new.account_id)
        .bind(&kind)
        .bind(&new.payload)
        .bind(new.run_after.unwrap_or(at))
        .bind(at)
        .bind(at)
        .fetch_one(self.storage.pool())
        .await?;

        Ok(Task {
            id: row.try_get("id")?,
            account_id: new.account_id,
            kind,
            payload: new.payload,
            state: TaskState::Queued,
            attempts: 0,
            run_after: new.run_after.unwrap_or(at),
            batch_id: None,
            last_error: None,
            created_at: at,
            updated_at: at,
        })
    }

    /// Newest first, because the interface shows what just happened.
    pub async fn list(&self, account_id: i64, limit: i64) -> Result<Vec<Task>, TaskError> {
        let rows = sqlx::query(
            "SELECT id, account_id, kind, payload, state, attempts, run_after, batch_id, last_error,
                    created_at, updated_at
             FROM tasks
             WHERE account_id = ?
             ORDER BY id DESC
             LIMIT ?",
        )
        .bind(account_id)
        .bind(limit)
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter().map(read_task).collect()
    }

    pub async fn get(&self, id: i64) -> Result<Task, TaskError> {
        let row = sqlx::query(
            "SELECT id, account_id, kind, payload, state, attempts, run_after, batch_id, last_error,
                    created_at, updated_at
             FROM tasks
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(self.storage.pool())
        .await?
        .ok_or(TaskError::NotFound(id))?;

        read_task(&row)
    }

    /// The next task in line, due or not. Looking before claiming is what
    /// lets the scheduler tell an empty queue from a queue that is waiting.
    pub async fn peek(&self, account_id: i64) -> Result<Option<Task>, TaskError> {
        let row = sqlx::query(
            "SELECT id, account_id, kind, payload, state, attempts, run_after, batch_id, last_error,
                    created_at, updated_at
             FROM tasks
             WHERE account_id = ? AND state = 'queued'
             ORDER BY run_after, id
             LIMIT 1",
        )
        .bind(account_id)
        .fetch_optional(self.storage.pool())
        .await?;

        row.as_ref().map(read_task).transpose()
    }

    /// When this account last acted, newest first. A task that was never
    /// claimed never reached Telegram, so it does not count.
    pub async fn recent(&self, account_id: i64, limit: i64) -> Result<Vec<i64>, TaskError> {
        let rows = sqlx::query(
            "SELECT updated_at FROM tasks
             WHERE account_id = ? AND attempts > 0
             ORDER BY updated_at DESC
             LIMIT ?",
        )
        .bind(account_id)
        .bind(limit)
        .fetch_all(self.storage.pool())
        .await?;

        rows.iter()
            .map(|row| Ok(row.try_get("updated_at")?))
            .collect()
    }

    /// Takes the next task due for this account and marks it running, in one
    /// statement. Two schedulers on the same database cannot take the same
    /// row, which is the whole reason this is not a select followed by an
    /// update.
    pub async fn claim(&self, account_id: i64, at: i64) -> Result<Option<Task>, TaskError> {
        let row = sqlx::query(
            "UPDATE tasks
             SET state = 'running', attempts = attempts + 1, updated_at = ?
             WHERE id = (
                 SELECT id FROM tasks
                 WHERE account_id = ? AND state = 'queued' AND run_after <= ?
                 ORDER BY run_after, id
                 LIMIT 1
             )
             RETURNING id, account_id, kind, payload, state, attempts, run_after, batch_id, last_error,
                       created_at, updated_at",
        )
        .bind(at)
        .bind(account_id)
        .bind(at)
        .fetch_optional(self.storage.pool())
        .await?;

        row.as_ref().map(read_task).transpose()
    }

    pub async fn succeed(&self, id: i64, at: i64) -> Result<(), TaskError> {
        self.settle(id, TaskState::Done, None, None, at).await
    }

    /// Gives up on the task and records why. A task cancelled while it was
    /// running is already settled, so this reports [`TaskError::Finished`]
    /// rather than quietly reviving it.
    pub async fn fail(&self, id: i64, error: &str, at: i64) -> Result<(), TaskError> {
        self.settle(id, TaskState::Failed, Some(error), None, at)
            .await
    }

    /// Puts the task back in the queue, not before `run_after`. Used for both
    /// backoff and flood waits, which differ only in how the moment is
    /// chosen.
    pub async fn retry(
        &self,
        id: i64,
        run_after: i64,
        error: &str,
        at: i64,
    ) -> Result<(), TaskError> {
        self.settle(id, TaskState::Queued, Some(error), Some(run_after), at)
            .await
    }

    /// Cancelling twice, or cancelling something already done, says what
    /// happened. The guard lives in `settle`, which every ending goes
    /// through.
    pub async fn cancel(&self, id: i64, at: i64) -> Result<(), TaskError> {
        self.settle(id, TaskState::Cancelled, None, None, at).await
    }

    async fn settle(
        &self,
        id: i64,
        state: TaskState,
        error: Option<&str>,
        run_after: Option<i64>,
        at: i64,
    ) -> Result<(), TaskError> {
        let updated = sqlx::query(
            "UPDATE tasks
             SET state = ?,
                 last_error = ?,
                 run_after = COALESCE(?, run_after),
                 updated_at = ?
             WHERE id = ? AND state IN ('queued', 'running')",
        )
        .bind(state.as_str())
        .bind(error)
        .bind(run_after)
        .bind(at)
        .bind(id)
        .execute(self.storage.pool())
        .await?
        .rows_affected();

        match updated {
            0 => Err(self.refuse(id).await),
            _ => Ok(()),
        }
    }

    /// Nothing changed, so say which of the two reasons it was: the task is
    /// gone, or it ended while this caller was holding it.
    async fn refuse(&self, id: i64) -> TaskError {
        match self.get(id).await {
            Ok(_) => TaskError::Finished(id),
            Err(error) => error,
        }
    }
}

pub(crate) fn read_task(row: &sqlx::sqlite::SqliteRow) -> Result<Task, TaskError> {
    Ok(Task {
        id: row.try_get("id")?,
        account_id: row.try_get("account_id")?,
        kind: row.try_get("kind")?,
        payload: row.try_get("payload")?,
        state: TaskState::parse(row.try_get("state")?),
        attempts: row.try_get("attempts")?,
        run_after: row.try_get("run_after")?,
        batch_id: row.try_get("batch_id")?,
        last_error: row.try_get("last_error")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Seconds since the epoch, for callers that have no clock of their own.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::NewAccount;

    async fn fixture() -> (Storage, i64) {
        let storage = Storage::open_in_memory().await.unwrap();
        let account = storage
            .accounts()
            .add(NewAccount {
                label: "work".to_owned(),
                phone: "+16505550100".to_owned(),
                proxy: None,
            })
            .await
            .unwrap();

        (storage, account.id)
    }

    fn task(account_id: i64, kind: &str) -> NewTask {
        NewTask {
            account_id,
            kind: kind.to_owned(),
            payload: "{}".to_owned(),
            run_after: None,
        }
    }

    #[tokio::test]
    async fn a_queued_task_shows_up_in_the_list() {
        let (storage, account) = fixture().await;
        let added = storage
            .tasks()
            .add(task(account, "rename"), now())
            .await
            .unwrap();

        assert_eq!(added.state, TaskState::Queued);
        assert_eq!(added.attempts, 0);
        assert_eq!(
            storage.tasks().list(account, 10).await.unwrap(),
            vec![added]
        );
    }

    #[tokio::test]
    async fn a_task_without_a_kind_is_refused() {
        let (storage, account) = fixture().await;

        assert!(matches!(
            storage.tasks().add(task(account, "  "), now()).await,
            Err(TaskError::EmptyKind)
        ));
    }

    #[tokio::test]
    async fn claiming_takes_one_task_and_counts_the_attempt() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        tasks.add(task(account, "first"), now()).await.unwrap();
        tasks.add(task(account, "second"), now()).await.unwrap();

        let claimed = tasks.claim(account, now()).await.unwrap().unwrap();

        assert_eq!(claimed.kind, "first");
        assert_eq!(claimed.state, TaskState::Running);
        assert_eq!(claimed.attempts, 1);
    }

    #[tokio::test]
    async fn a_running_task_cannot_be_claimed_again() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        tasks.add(task(account, "only one"), now()).await.unwrap();

        assert!(tasks.claim(account, now()).await.unwrap().is_some());
        assert!(tasks.claim(account, now()).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_task_held_back_is_not_due_yet() {
        let (storage, account) = fixture().await;
        let at = now();
        storage
            .tasks()
            .add(
                NewTask {
                    run_after: Some(at + 60),
                    ..task(account, "later")
                },
                at,
            )
            .await
            .unwrap();

        assert!(storage.tasks().claim(account, at).await.unwrap().is_none());
        assert!(
            storage
                .tasks()
                .claim(account, at + 60)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn tasks_belong_to_their_own_account() {
        let (storage, account) = fixture().await;
        let other = storage
            .accounts()
            .add(NewAccount {
                label: "spare".to_owned(),
                phone: "+16505550101".to_owned(),
                proxy: None,
            })
            .await
            .unwrap();
        storage
            .tasks()
            .add(task(account, "theirs"), now())
            .await
            .unwrap();

        assert!(
            storage
                .tasks()
                .claim(other.id, now())
                .await
                .unwrap()
                .is_none()
        );
        assert!(storage.tasks().list(other.id, 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_retry_goes_back_to_the_queue_with_its_reason() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        let added = tasks.add(task(account, "flaky"), now()).await.unwrap();
        tasks.claim(account, now()).await.unwrap();

        let at = now() + 120;
        tasks
            .retry(added.id, at, "FLOOD_WAIT", now())
            .await
            .unwrap();

        let back = tasks.get(added.id).await.unwrap();
        assert_eq!(back.state, TaskState::Queued);
        assert_eq!(back.run_after, at);
        assert_eq!(back.last_error.as_deref(), Some("FLOOD_WAIT"));
        assert_eq!(back.attempts, 1);
    }

    #[tokio::test]
    async fn finishing_closes_the_task_for_good() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        let added = tasks.add(task(account, "rename"), now()).await.unwrap();

        tasks.succeed(added.id, now()).await.unwrap();

        assert_eq!(tasks.get(added.id).await.unwrap().state, TaskState::Done);
        assert!(matches!(
            tasks.cancel(added.id, now()).await,
            Err(TaskError::Finished(_))
        ));
    }

    #[tokio::test]
    async fn a_task_cancelled_while_it_ran_is_not_revived() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        let added = tasks.add(task(account, "rename"), now()).await.unwrap();
        tasks.claim(account, now()).await.unwrap();

        tasks.cancel(added.id, now()).await.unwrap();

        // Whatever the runner comes back with, it is too late.
        assert!(matches!(
            tasks.succeed(added.id, now()).await,
            Err(TaskError::Finished(_))
        ));
        assert!(matches!(
            tasks.retry(added.id, now() + 30, "flood wait", now()).await,
            Err(TaskError::Finished(_))
        ));
        assert_eq!(
            tasks.get(added.id).await.unwrap().state,
            TaskState::Cancelled
        );
    }

    #[tokio::test]
    async fn a_cancelled_task_is_never_claimed() {
        let (storage, account) = fixture().await;
        let tasks = storage.tasks();
        let added = tasks.add(task(account, "nevermind"), now()).await.unwrap();

        tasks.cancel(added.id, now()).await.unwrap();

        assert_eq!(
            tasks.get(added.id).await.unwrap().state,
            TaskState::Cancelled
        );
        assert!(tasks.claim(account, now()).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn removing_an_account_takes_its_tasks_with_it() {
        let (storage, account) = fixture().await;
        storage
            .tasks()
            .add(task(account, "doomed"), now())
            .await
            .unwrap();

        storage.accounts().remove(account).await.unwrap();

        assert!(storage.tasks().list(account, 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_task_that_is_not_there_says_so() {
        let (storage, _) = fixture().await;

        assert!(matches!(
            storage.tasks().get(404).await,
            Err(TaskError::NotFound(404))
        ));
        assert!(matches!(
            storage.tasks().fail(404, "gone", now()).await,
            Err(TaskError::NotFound(404))
        ));
    }
}
