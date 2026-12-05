-- One order aimed at a group, and the tasks it turned into.
--
-- The tasks are the real work: limits and flood waits live on the account, so
-- the scheduler keeps picking rows by account and knows nothing about this
-- table. A batch sits above them and answers the two questions a group order
-- raises: how far has it got, and stop the rest of it.
CREATE TABLE batches (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Where it came from. A deleted group leaves the batch standing, because
    -- the tasks it produced are already out there.
    group_id   INTEGER REFERENCES groups (id) ON DELETE SET NULL,
    -- The name as it read when the order was placed, so the history still
    -- says something after a rename or a delete.
    group_name TEXT    NOT NULL,
    kind       TEXT    NOT NULL,
    payload    TEXT    NOT NULL,
    created_at INTEGER NOT NULL
);

-- Null for every task placed on a single account, which is most of them.
ALTER TABLE tasks ADD COLUMN batch_id INTEGER REFERENCES batches (id) ON DELETE SET NULL;

-- Progress and cancellation ask the same thing: the states in this batch.
CREATE INDEX tasks_by_batch ON tasks (batch_id, state);
