//! Deciding what runs next on one account, and what a failure costs.
//!
//! The scheduler owns the decision, not the work. Running a task needs a
//! connection to Telegram, which belongs to the layer above, so the caller
//! passes a [`Runner`] and the scheduler only says when to call it.

use std::future::Future;

use crate::limits::{Limits, Verdict};
use crate::storage::{Storage, StorageError};
use crate::tasks::{Task, TaskError};
use crate::telegram::TelegramError;

#[derive(Debug, thiserror::Error)]
pub enum SchedulerError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Why an attempt did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    /// Telegram asked to be left alone for this long.
    pub flood_wait: Option<u32>,
    /// Trying again would fail the same way, so attempts are not spent on it.
    pub permanent: bool,
}

impl From<TelegramError> for Failure {
    fn from(error: TelegramError) -> Self {
        let message = error.to_string();
        match error {
            TelegramError::FloodWait(seconds) => Self {
                message,
                flood_wait: Some(seconds),
                permanent: false,
            },
            // Being banned from a chat or handed an identifier this account
            // never knew does not get better by waiting.
            TelegramError::NotAllowed
            | TelegramError::UnknownChat(_)
            | TelegramError::Unknown(_) => Self {
                message,
                flood_wait: None,
                permanent: true,
            },
            TelegramError::Telegram(_) => Self {
                message,
                flood_wait: None,
                permanent: false,
            },
        }
    }
}

/// Whatever actually does the work.
pub trait Runner {
    fn run(&self, task: &Task) -> impl Future<Output = Result<(), Failure>> + Send;
}

/// What one pass did, and what the caller should do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Nothing is queued for this account.
    Idle,
    /// Something is queued, but not before this moment.
    Waiting(i64),
    Done(i64),
    Retrying {
        task: i64,
        at: i64,
    },
    Failed(i64),
    /// It was cancelled while it ran. Whatever it did reached Telegram all
    /// the same; what did not happen is the second attempt.
    Cancelled(i64),
}

pub struct Scheduler {
    storage: Storage,
    limits: Limits,
}

impl Scheduler {
    pub fn new(storage: Storage, limits: Limits) -> Self {
        Self { storage, limits }
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// One task, at most. Deciding and running live in the same pass so a
    /// task cannot be claimed and then left running by a caller that forgets
    /// to come back.
    pub async fn tick<R: Runner>(
        &self,
        account_id: i64,
        runner: &R,
        now: i64,
        roll: f64,
    ) -> Result<Tick, SchedulerError> {
        let tasks = self.storage.tasks();

        let Some(next) = tasks.peek(account_id).await? else {
            return Ok(Tick::Idle);
        };
        if next.run_after > now {
            return Ok(Tick::Waiting(next.run_after));
        }

        let recent = tasks
            .recent(account_id, self.limits.per_hour as i64)
            .await?;
        let slot = self.limits.next_slot(&recent, now, roll);
        if slot > now {
            return Ok(Tick::Waiting(slot));
        }

        // Between the look and the claim another scheduler may have taken it.
        let Some(task) = tasks.claim(account_id, now).await? else {
            return Ok(Tick::Idle);
        };

        match runner.run(&task).await {
            Ok(()) => outcome(
                tasks.succeed(task.id, now).await,
                Tick::Done(task.id),
                task.id,
            ),
            Err(failure) => self.settle(&task, failure, now).await,
        }
    }

    async fn settle(
        &self,
        task: &Task,
        failure: Failure,
        now: i64,
    ) -> Result<Tick, SchedulerError> {
        let tasks = self.storage.tasks();

        let verdict = match failure.permanent {
            true => Verdict::GiveUp,
            false => self
                .limits
                .after_failure(task.attempts, now, failure.flood_wait),
        };

        match verdict {
            Verdict::Retry(at) => outcome(
                tasks.retry(task.id, at, &failure.message, now).await,
                Tick::Retrying { task: task.id, at },
                task.id,
            ),
            Verdict::GiveUp => outcome(
                tasks.fail(task.id, &failure.message, now).await,
                Tick::Failed(task.id),
                task.id,
            ),
        }
    }
}

/// Reading back what the queue did with the result.
///
/// The claim and the write are not one moment, and in between the task may
/// have been cancelled, on its own or with the rest of its batch. That is an
/// outcome of the pass, not a failure of it.
fn outcome(wrote: Result<(), TaskError>, done: Tick, id: i64) -> Result<Tick, SchedulerError> {
    match wrote {
        Ok(()) => Ok(done),
        Err(TaskError::Finished(_)) => Ok(Tick::Cancelled(id)),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;
    use crate::accounts::NewAccount;
    use crate::tasks::{NewTask, TaskState};

    const NOW: i64 = 1_700_000_000;

    /// Answers with whatever the test put in, and remembers what it was
    /// asked to run.
    struct Scripted {
        answers: Mutex<Vec<Result<(), Failure>>>,
        seen: Mutex<Vec<i64>>,
    }

    impl Scripted {
        fn new(answers: Vec<Result<(), Failure>>) -> Self {
            Self {
                answers: Mutex::new(answers),
                seen: Mutex::new(Vec::new()),
            }
        }

        fn ok() -> Self {
            Self::new(vec![Ok(())])
        }

        fn failing(message: &str, flood_wait: Option<u32>, permanent: bool) -> Self {
            Self::new(vec![Err(Failure {
                message: message.to_owned(),
                flood_wait,
                permanent,
            })])
        }

        fn seen(&self) -> Vec<i64> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl Runner for Scripted {
        async fn run(&self, task: &Task) -> Result<(), Failure> {
            self.seen.lock().unwrap().push(task.id);
            let mut answers = self.answers.lock().unwrap();
            match answers.is_empty() {
                true => Ok(()),
                false => answers.remove(0),
            }
        }
    }

    fn limits() -> Limits {
        Limits {
            gap: Duration::from_secs(10),
            jitter: 0.0,
            per_hour: 3,
            backoff: Duration::from_secs(30),
            backoff_ceiling: Duration::from_secs(300),
            attempts: 2,
        }
    }

    async fn fixture() -> (Scheduler, Storage, i64) {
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

        (
            Scheduler::new(storage.clone(), limits()),
            storage,
            account.id,
        )
    }

    async fn queue(storage: &Storage, account_id: i64, run_after: Option<i64>) -> i64 {
        storage
            .tasks()
            .add(
                NewTask {
                    account_id,
                    kind: "rename".to_owned(),
                    payload: "{}".to_owned(),
                    run_after,
                },
                NOW,
            )
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn an_empty_queue_is_idle() {
        let (scheduler, _, account) = fixture().await;
        let runner = Scripted::ok();

        assert_eq!(
            scheduler.tick(account, &runner, NOW, 0.0).await.unwrap(),
            Tick::Idle
        );
        assert!(runner.seen().is_empty());
    }

    #[tokio::test]
    async fn a_task_held_back_reports_when_to_come_again() {
        let (scheduler, storage, account) = fixture().await;
        queue(&storage, account, Some(NOW + 60)).await;
        let runner = Scripted::ok();

        assert_eq!(
            scheduler.tick(account, &runner, NOW, 0.0).await.unwrap(),
            Tick::Waiting(NOW + 60)
        );
        assert!(runner.seen().is_empty());
    }

    #[tokio::test]
    async fn a_due_task_runs_and_is_marked_done() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Scripted::ok();

        assert_eq!(
            scheduler.tick(account, &runner, NOW, 0.0).await.unwrap(),
            Tick::Done(task)
        );
        assert_eq!(runner.seen(), vec![task]);
        assert_eq!(
            storage.tasks().get(task).await.unwrap().state,
            TaskState::Done
        );
    }

    #[tokio::test]
    async fn the_gap_holds_the_next_task_back() {
        let (scheduler, storage, account) = fixture().await;
        queue(&storage, account, None).await;
        queue(&storage, account, None).await;
        let runner = Scripted::new(vec![Ok(()), Ok(())]);

        scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();
        let second = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(second, Tick::Waiting(NOW + 10));
        assert_eq!(runner.seen().len(), 1);
    }

    #[tokio::test]
    async fn a_failure_goes_back_to_the_queue_with_a_backoff() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Scripted::failing("NETWORK", None, false);

        let tick = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(tick, Tick::Retrying { task, at: NOW + 30 });
        let back = storage.tasks().get(task).await.unwrap();
        assert_eq!(back.state, TaskState::Queued);
        assert_eq!(back.last_error.as_deref(), Some("NETWORK"));
    }

    #[tokio::test]
    async fn a_flood_wait_sets_the_moment_telegram_asked_for() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Scripted::failing("FLOOD_WAIT", Some(900), false);

        let tick = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(
            tick,
            Tick::Retrying {
                task,
                at: NOW + 900
            }
        );
    }

    #[tokio::test]
    async fn a_permanent_failure_does_not_spend_attempts() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Scripted::failing("not allowed", None, true);

        let tick = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(tick, Tick::Failed(task));
        let settled = storage.tasks().get(task).await.unwrap();
        assert_eq!(settled.state, TaskState::Failed);
        assert_eq!(settled.attempts, 1);
    }

    #[tokio::test]
    async fn attempts_run_out_and_the_task_is_given_up_on() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Scripted::new(vec![
            Err(Failure {
                message: "first".to_owned(),
                flood_wait: None,
                permanent: false,
            }),
            Err(Failure {
                message: "second".to_owned(),
                flood_wait: None,
                permanent: false,
            }),
        ]);

        let first = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();
        assert!(matches!(first, Tick::Retrying { .. }));

        // Far enough ahead that neither the backoff nor the gap is in the way.
        let later = NOW + 3600;
        let second = scheduler.tick(account, &runner, later, 0.0).await.unwrap();

        assert_eq!(second, Tick::Failed(task));
        assert_eq!(
            storage
                .tasks()
                .get(task)
                .await
                .unwrap()
                .last_error
                .as_deref(),
            Some("second")
        );
    }

    #[tokio::test]
    async fn a_cancelled_task_is_never_handed_to_the_runner() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        storage.tasks().cancel(task, NOW).await.unwrap();
        let runner = Scripted::ok();

        assert_eq!(
            scheduler.tick(account, &runner, NOW, 0.0).await.unwrap(),
            Tick::Idle
        );
        assert!(runner.seen().is_empty());
    }

    #[tokio::test]
    async fn the_hourly_quota_stops_an_account_that_has_done_enough() {
        let (scheduler, storage, account) = fixture().await;
        let runner = Scripted::new(vec![Ok(()), Ok(()), Ok(()), Ok(())]);

        // Three fit in the window, the fourth waits for the first to age out.
        for step in 0..3 {
            queue(&storage, account, None).await;
            let tick = scheduler
                .tick(account, &runner, NOW + step * 20, 0.0)
                .await
                .unwrap();
            assert!(matches!(tick, Tick::Done(_)), "step {step}: {tick:?}");
        }

        queue(&storage, account, None).await;
        let tick = scheduler
            .tick(account, &runner, NOW + 60, 0.0)
            .await
            .unwrap();

        assert_eq!(tick, Tick::Waiting(NOW + 3600));
        assert_eq!(runner.seen().len(), 3);
    }

    /// Stops the task it is handed before answering, the way the app does
    /// when someone cancels a batch that has already started running.
    struct Interrupted {
        storage: Storage,
        answer: Result<(), Failure>,
    }

    impl Runner for Interrupted {
        async fn run(&self, task: &Task) -> Result<(), Failure> {
            self.storage.tasks().cancel(task.id, NOW).await.unwrap();
            self.answer.clone()
        }
    }

    #[tokio::test]
    async fn a_task_cancelled_while_it_ran_is_reported_as_cancelled() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Interrupted {
            storage: storage.clone(),
            answer: Ok(()),
        };

        let tick = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(tick, Tick::Cancelled(task));
        assert_eq!(
            storage.tasks().get(task).await.unwrap().state,
            TaskState::Cancelled
        );
    }

    #[tokio::test]
    async fn a_cancelled_task_is_not_put_back_for_another_attempt() {
        let (scheduler, storage, account) = fixture().await;
        let task = queue(&storage, account, None).await;
        let runner = Interrupted {
            storage: storage.clone(),
            answer: Err(Failure {
                message: "flood wait".to_owned(),
                flood_wait: Some(30),
                permanent: false,
            }),
        };

        let tick = scheduler.tick(account, &runner, NOW, 0.0).await.unwrap();

        assert_eq!(tick, Tick::Cancelled(task));
        assert_eq!(
            storage.tasks().get(task).await.unwrap().state,
            TaskState::Cancelled
        );
    }
}
