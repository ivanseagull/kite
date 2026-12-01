CREATE TABLE accounts (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    label      TEXT    NOT NULL UNIQUE,
    phone      TEXT    NOT NULL UNIQUE,
    api_id     INTEGER NOT NULL,
    -- Sealed by the vault. The context they were sealed under includes the
    -- phone, so a blob moved to another row stops opening.
    api_hash   BLOB    NOT NULL,
    session    BLOB,
    proxy      TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
