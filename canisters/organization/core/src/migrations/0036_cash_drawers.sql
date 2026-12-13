-- Cash drawers (#92; decision 0014 "Cash sales", mockup board 20). Owned by the
-- cash module (`bos_core::cash`). Amounts are integer cents. A bag's deposit is
-- matched in the bank inbox as a `bank_match` row of kind `cash_bag` (#89).

-- One drawer per location, with the float it opens with.
CREATE TABLE cash_drawer (
    id             INTEGER PRIMARY KEY,
    unit_id        INTEGER NOT NULL REFERENCES node (id),
    name           TEXT    NOT NULL,
    float_cents    INTEGER NOT NULL CHECK (float_cents >= 0),
    archived       INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX cash_drawer_unit ON cash_drawer (unit_id) WHERE archived = 0;

-- Cash taken out of the drawer for a business expense, with its receipt photo.
CREATE TABLE cash_paid_out (
    id               INTEGER PRIMARY KEY,
    drawer_id        INTEGER NOT NULL REFERENCES cash_drawer (id),
    business_day     TEXT    NOT NULL,
    amount_cents     INTEGER NOT NULL CHECK (amount_cents > 0),
    description      TEXT    NOT NULL,
    account_id       INTEGER NOT NULL REFERENCES account (id),
    receipt_file_id  INTEGER NOT NULL REFERENCES file (id),
    journal_id       INTEGER NOT NULL REFERENCES journal (id),
    created_by       TEXT    NOT NULL,
    created_at_ns    INTEGER NOT NULL
) STRICT;
CREATE INDEX cash_paid_out_day ON cash_paid_out (drawer_id, business_day);

-- A drawer's close for a business day: the blind count and what was expected
-- (float plus cash sales, less cash refunds and paid-outs) at that moment.
-- `review` waits for the owner (more than $10 off); `reopened` is kept for the
-- record and the day can be closed again.
CREATE TABLE cash_close (
    id                    INTEGER PRIMARY KEY,
    drawer_id             INTEGER NOT NULL REFERENCES cash_drawer (id),
    business_day          TEXT    NOT NULL,
    float_cents           INTEGER NOT NULL,
    cash_sales_cents      INTEGER NOT NULL,
    cash_refunds_cents    INTEGER NOT NULL,
    paid_out_cents        INTEGER NOT NULL,
    expected_cents        INTEGER NOT NULL,
    counted_cents         INTEGER NOT NULL CHECK (counted_cents >= 0),
    note                  TEXT,
    status                TEXT    NOT NULL CHECK (status IN ('closed', 'review', 'reopened')),
    -- Posts cash over and short; NULL while in review or when it balanced.
    over_short_journal_id INTEGER REFERENCES journal (id),
    closed_by             TEXT    NOT NULL,
    closed_at_ns          INTEGER NOT NULL,
    reviewed_by           TEXT,
    reviewed_at_ns        INTEGER,
    review_note           TEXT
) STRICT;
CREATE UNIQUE INDEX cash_close_day ON cash_close (drawer_id, business_day)
    WHERE status != 'reopened';
CREATE INDEX cash_close_review ON cash_close (status) WHERE status = 'review';

-- What was bagged for the bank at close (count less the float) and the journal
-- that moved it to deposits in transit.
CREATE TABLE cash_bag (
    id              INTEGER PRIMARY KEY,
    close_id        INTEGER NOT NULL UNIQUE REFERENCES cash_close (id),
    amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),
    journal_id      INTEGER NOT NULL REFERENCES journal (id),
    cancelled       INTEGER NOT NULL DEFAULT 0 CHECK (cancelled IN (0, 1)),
    reminded_at_ns  INTEGER,
    created_at_ns   INTEGER NOT NULL
) STRICT;
