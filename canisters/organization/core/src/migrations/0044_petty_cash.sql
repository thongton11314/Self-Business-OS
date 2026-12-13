-- Petty cash per location (#145; design doc module 8, "optional petty cash per
-- location"). Owned by the petty cash module (`bos_core::petty_cash`). Amounts
-- are integer cents. The fund's money sits in account 1060 Petty cash, on lines
-- tagged with the location; the fund's balance is the sum of its entries.

-- One fund per location.
CREATE TABLE petty_cash_fund (
    id             INTEGER PRIMARY KEY,
    unit_id        INTEGER NOT NULL REFERENCES node (id),
    name           TEXT    NOT NULL,
    archived       INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX petty_cash_fund_unit ON petty_cash_fund (unit_id) WHERE archived = 0;

-- Everything that changed a fund's balance. `amount_cents` is the change: a
-- purchase is negative, a top-up positive, a count the difference it found.
-- A purchase has an expense account and a receipt; a top-up the bank account it
-- came from; a count what was counted. `journal_id` is NULL for a count that
-- matched.
CREATE TABLE petty_cash_entry (
    id               INTEGER PRIMARY KEY,
    fund_id          INTEGER NOT NULL REFERENCES petty_cash_fund (id),
    kind             TEXT    NOT NULL CHECK (kind IN ('purchase', 'top_up', 'count')),
    entry_date       TEXT    NOT NULL,
    amount_cents     INTEGER NOT NULL,
    description      TEXT    NOT NULL,
    account_id       INTEGER REFERENCES account (id),
    receipt_file_id  INTEGER REFERENCES file (id),
    bank_account_id  INTEGER REFERENCES bank_account (id),
    counted_cents    INTEGER,
    journal_id       INTEGER REFERENCES journal (id),
    created_by       TEXT    NOT NULL,
    created_at_ns    INTEGER NOT NULL,
    CHECK (kind != 'purchase' OR (amount_cents < 0 AND account_id IS NOT NULL
                                  AND receipt_file_id IS NOT NULL)),
    CHECK (kind != 'top_up' OR (amount_cents > 0 AND bank_account_id IS NOT NULL)),
    CHECK (kind != 'count' OR counted_cents IS NOT NULL)
) STRICT;
CREATE INDEX petty_cash_entry_fund ON petty_cash_entry (fund_id, id);
