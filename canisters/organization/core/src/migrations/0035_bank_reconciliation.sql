-- Monthly bank reconciliation (#89): a month of a bank account agreed to the
-- statement by one person and signed off by another. A signed-off month locks
-- its lines.
CREATE TABLE bank_reconciliation (
    bank_account_id     INTEGER NOT NULL REFERENCES bank_account (id),
    -- YYYYMM.
    period              INTEGER NOT NULL,
    statement_end_cents INTEGER NOT NULL,
    statement_file_id   INTEGER REFERENCES file (id),
    prepared_by         TEXT    NOT NULL,
    prepared_at_ns      INTEGER NOT NULL,
    signed_off_by       TEXT,
    signed_off_at_ns    INTEGER,
    PRIMARY KEY (bank_account_id, period)
) STRICT, WITHOUT ROWID;
