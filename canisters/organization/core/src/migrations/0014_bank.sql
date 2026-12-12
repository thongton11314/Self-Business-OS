-- Bank accounts and the bank inbox (#87; design doc "Bank connections", module 9,
-- review S7). Owned by the bank module (`bos_core::bank`). Amounts are integer
-- cents; a positive amount is money in, a negative amount money out.

-- One per real bank or card account, in one company. Only the last four digits
-- of the account number are kept.
CREATE TABLE bank_account (
    id                INTEGER PRIMARY KEY,
    legal_entity_id   INTEGER NOT NULL REFERENCES node (id),
    name              TEXT    NOT NULL,
    institution       TEXT    NOT NULL DEFAULT '',
    last4             TEXT    NOT NULL DEFAULT '',
    kind              TEXT    NOT NULL CHECK (kind IN ('checking', 'savings', 'credit_card')),
    ledger_account_id INTEGER NOT NULL REFERENCES account (id),
    archived          INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by        TEXT    NOT NULL,
    updated_at_ns     INTEGER NOT NULL
) STRICT;
CREATE INDEX bank_account_entity ON bank_account (legal_entity_id);

-- Which location or office the account belongs to, from a date on (design doc
-- "Core data model": operating unit, dated history).
CREATE TABLE bank_account_unit (
    bank_account_id INTEGER NOT NULL REFERENCES bank_account (id),
    effective_on    TEXT    NOT NULL,
    unit_id         INTEGER NOT NULL REFERENCES node (id),
    PRIMARY KEY (bank_account_id, effective_on)
) STRICT, WITHOUT ROWID;

-- The saved column mapping for files from this account's bank.
CREATE TABLE bank_mapping (
    bank_account_id    INTEGER PRIMARY KEY REFERENCES bank_account (id),
    date_column        TEXT    NOT NULL,
    description_column TEXT    NOT NULL,
    amount_column      TEXT,
    debit_column       TEXT,
    credit_column      TEXT,
    id_column          TEXT,
    date_format        TEXT    NOT NULL,
    money_out_negative INTEGER NOT NULL CHECK (money_out_negative IN (0, 1)),
    updated_by         TEXT    NOT NULL,
    updated_at_ns      INTEGER NOT NULL
) STRICT;

-- One file import, sent by the browser in batches (each one call). Batches
-- already stored are listed so an interrupted import resumes where it stopped.
CREATE TABLE bank_import (
    id              INTEGER PRIMARY KEY,
    bank_account_id INTEGER NOT NULL REFERENCES bank_account (id),
    file_name       TEXT    NOT NULL,
    file_digest     BLOB    NOT NULL CHECK (length(file_digest) = 32),
    total_batches   INTEGER NOT NULL CHECK (total_batches > 0),
    lines_new       INTEGER NOT NULL DEFAULT 0,
    lines_duplicate INTEGER NOT NULL DEFAULT 0,
    status          TEXT    NOT NULL CHECK (status IN ('running', 'done')),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    finished_at_ns  INTEGER
) STRICT;
CREATE INDEX bank_import_account ON bank_import (bank_account_id, file_digest);

CREATE TABLE bank_import_batch (
    import_id   INTEGER NOT NULL REFERENCES bank_import (id),
    batch_index INTEGER NOT NULL,
    PRIMARY KEY (import_id, batch_index)
) STRICT, WITHOUT ROWID;

-- The bank inbox: every line from every source, once. `dedup_key` is a digest of
-- the provider's id when there is one, else of date, amount, description and
-- the line's occurrence in its file (two identical coffees on one day stay two).
CREATE TABLE bank_line (
    id              INTEGER PRIMARY KEY,
    bank_account_id INTEGER NOT NULL REFERENCES bank_account (id),
    posted_on       TEXT    NOT NULL,
    amount_cents    INTEGER NOT NULL CHECK (amount_cents != 0),
    description     TEXT    NOT NULL,
    provider_id     TEXT,
    source          TEXT    NOT NULL CHECK (source IN ('file', 'simplefin', 'plaid')),
    import_id       INTEGER REFERENCES bank_import (id),
    dedup_key       BLOB    NOT NULL CHECK (length(dedup_key) = 32),
    status          TEXT    NOT NULL DEFAULT 'new'
                        CHECK (status IN ('new', 'matched', 'categorized', 'excluded')),
    created_at_ns   INTEGER NOT NULL,
    UNIQUE (bank_account_id, dedup_key)
) STRICT;
CREATE INDEX bank_line_inbox ON bank_line (bank_account_id, status, posted_on);
