-- Plaid bank feeds (#88; decision 0020 #2), alongside SimpleFIN. Owned by the
-- plaid module (`bos_core::plaid`). One row per bank sign-in ("item") made through
-- Plaid Link on the Integrations page, and the accounts it shows, for the bank
-- feed picker. The access token is only read to make the call; nothing returns it.

CREATE TABLE plaid_item (
    item_id         TEXT    PRIMARY KEY NOT NULL,
    -- Which key it was made with: the live one or the sandbox (test data).
    service         TEXT    NOT NULL CHECK (service IN ('plaid', 'plaid-sandbox')),
    access_token    BLOB    NOT NULL,
    institution     TEXT    NOT NULL DEFAULT '',
    -- Where the next /transactions/sync starts; NULL reads the whole history again.
    cursor          TEXT,
    -- A new live connection waits 24 hours before it reads (0003 #9).
    active_from_ns  INTEGER NOT NULL,
    connected_by    TEXT    NOT NULL,
    connected_at_ns INTEGER NOT NULL,
    last_read_ns    INTEGER,
    last_error      TEXT,
    -- More pages were waiting when the last read stopped.
    has_more        INTEGER NOT NULL DEFAULT 0 CHECK (has_more IN (0, 1))
) STRICT;

CREATE TABLE plaid_account (
    account_id    TEXT    PRIMARY KEY NOT NULL,
    item_id       TEXT    NOT NULL REFERENCES plaid_item (item_id) ON DELETE CASCADE,
    name          TEXT    NOT NULL DEFAULT '',
    mask          TEXT    NOT NULL DEFAULT '',
    currency      TEXT    NOT NULL DEFAULT '',
    balance_cents INTEGER
) STRICT;

CREATE INDEX plaid_account_item ON plaid_account (item_id);
