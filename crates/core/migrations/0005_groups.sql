-- Groups of accounts. A group is a name; the link table is the part that
-- matters, because an account belongs to any number of groups at once and a
-- task aimed at a group has to be able to read the membership back.
CREATE TABLE groups (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE account_groups (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    group_id   INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    added_at   INTEGER NOT NULL,
    -- One row per pair, so adding an account twice is a no-op rather than a
    -- duplicate the queue would later act on twice.
    PRIMARY KEY (account_id, group_id)
);

-- The primary key already covers "which groups is this account in". This is
-- the other direction, which is what listing a group's members asks.
CREATE INDEX account_groups_by_group ON account_groups (group_id, account_id);
