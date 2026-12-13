-- Bank feeds (#88; decision 0020 #2): which provider account fills which bank
-- account, and where the reads are. Owned by the feeds module (`bos_core::feeds`);
-- lines land in `bank_line` through the bank module, deduplicated by the
-- provider's transaction id.

CREATE TABLE bank_feed (
    bank_account_id     INTEGER PRIMARY KEY REFERENCES bank_account (id),
    provider            TEXT    NOT NULL CHECK (provider IN ('simplefin', 'plaid')),
    provider_account_id TEXT    NOT NULL,
    provider_name       TEXT    NOT NULL DEFAULT '',
    linked_by           TEXT    NOT NULL,
    linked_at_ns        INTEGER NOT NULL,
    lines_added         INTEGER NOT NULL DEFAULT 0,
    UNIQUE (provider, provider_account_id)
) STRICT;

-- One row per provider: the next window to read and how the last run went.
CREATE TABLE feed_state (
    provider        TEXT    PRIMARY KEY NOT NULL CHECK (provider IN ('simplefin', 'plaid')),
    next_start_secs INTEGER NOT NULL,
    window_days     INTEGER NOT NULL,
    last_run_ns     INTEGER,
    last_error      TEXT,
    -- The provider's own messages for the user (for SimpleFIN, its errlist).
    notes           TEXT
) STRICT;
