-- Work waiting to be done, one row per task. On disk rather than in memory
-- because a queue that forgets itself on restart is worse than no queue: the
-- caller cannot tell what ran.
CREATE TABLE tasks (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    kind       TEXT    NOT NULL,
    -- Arguments as JSON. The engine never reads them, only the task does.
    payload    TEXT    NOT NULL,
    state      TEXT    NOT NULL,
    attempts   INTEGER NOT NULL,
    -- Not before this moment. Backoff and flood waits both land here.
    run_after  INTEGER NOT NULL,
    last_error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

-- What the scheduler asks on every tick: anything due for this account.
CREATE INDEX tasks_due ON tasks (account_id, state, run_after);
