-- Book entries ticked as on a month's bank statement (#641, board 125).
-- Entries matched to a bank line tick themselves and aren't stored here.
CREATE TABLE bank_reconcile_tick (
    bank_account_id INTEGER NOT NULL REFERENCES bank_account (id),
    -- YYYYMM.
    period          INTEGER NOT NULL,
    journal_id      INTEGER NOT NULL REFERENCES journal (id),
    ticked_by       TEXT    NOT NULL,
    ticked_at_ns    INTEGER NOT NULL,
    PRIMARY KEY (bank_account_id, period, journal_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX bank_reconcile_tick_journal ON bank_reconcile_tick (journal_id);
