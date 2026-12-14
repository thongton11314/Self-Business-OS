-- Paper checks (#302): a register per bank account. Recording a check posts
-- its payment at once (a bill payment, or the account and location picked);
-- the bank line that clears it is matched to that journal without posting
-- again. Voiding posts the reversal and reopens the bill.
CREATE TABLE bank_check (
    id               INTEGER PRIMARY KEY,
    bank_account_id  INTEGER NOT NULL REFERENCES bank_account (id),
    number           INTEGER NOT NULL CHECK (number > 0),
    issued_on        TEXT    NOT NULL,
    payee            TEXT    NOT NULL,
    amount_cents     INTEGER NOT NULL CHECK (amount_cents > 0),
    memo             TEXT    NOT NULL DEFAULT '',
    bill_id          INTEGER REFERENCES bill (id),
    account_id       INTEGER REFERENCES account (id),
    unit_id          INTEGER REFERENCES node (id),
    journal_id       INTEGER NOT NULL UNIQUE REFERENCES journal (id),
    voided_on        TEXT,
    void_journal_id  INTEGER REFERENCES journal (id),
    created_by       TEXT    NOT NULL,
    created_at_ns    INTEGER NOT NULL,
    UNIQUE (bank_account_id, number),
    CHECK ((bill_id IS NULL) != (account_id IS NULL))
) STRICT;
