-- The api_id belongs to the application, not to an account. One registration
-- at my.telegram.org serves every account that signs in through this app, so
-- asking for it once beats asking on every account.
CREATE TABLE credentials (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    api_id     INTEGER NOT NULL,
    -- Sealed by the vault, like everything else that is worth stealing.
    api_hash   BLOB    NOT NULL,
    updated_at INTEGER NOT NULL
);

ALTER TABLE accounts DROP COLUMN api_id;
ALTER TABLE accounts DROP COLUMN api_hash;
