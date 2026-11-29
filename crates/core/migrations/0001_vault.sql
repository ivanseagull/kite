-- One row, guarded by the CHECK so a second vault cannot be written by mistake.
CREATE TABLE vault (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    salt        BLOB    NOT NULL,
    memory_kib  INTEGER NOT NULL,
    iterations  INTEGER NOT NULL,
    parallelism INTEGER NOT NULL,
    verifier    BLOB    NOT NULL,
    created_at  INTEGER NOT NULL
);
