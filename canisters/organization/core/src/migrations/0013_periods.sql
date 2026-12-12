-- Periods, the close checklist and reopen requests (design doc "Month-end close",
-- module 10; issue #95). A month with no row is open.
CREATE TABLE period_close (
    legal_entity_id   INTEGER NOT NULL REFERENCES node (id),
    period            INTEGER NOT NULL,            -- YYYYMM
    status            TEXT    NOT NULL CHECK (status IN ('open', 'soft_closed', 'hard_closed')),
    soft_closed_by    TEXT,
    soft_closed_at_ns INTEGER,
    hard_closed_by    TEXT,
    hard_closed_at_ns INTEGER,
    -- Last time the status changed; a reopen that takes effect after it wins.
    changed_at_ns     INTEGER NOT NULL,
    PRIMARY KEY (legal_entity_id, period)
) STRICT;

-- One row per location, month and checklist item once someone ticks it.
CREATE TABLE close_check (
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    period          INTEGER NOT NULL,
    unit_id         INTEGER NOT NULL REFERENCES node (id),
    item            TEXT    NOT NULL CHECK (item IN
                        ('drawers_closed', 'bank_reconciled', 'documents_approved')),
    state           TEXT    NOT NULL CHECK (state IN ('done', 'not_needed')),
    note            TEXT    NOT NULL DEFAULT '',
    by_principal    TEXT    NOT NULL,
    at_ns           INTEGER NOT NULL,
    PRIMARY KEY (legal_entity_id, period, unit_id, item)
) STRICT, WITHOUT ROWID;

-- Reopening a hard-closed month: the owner approves, and it takes effect
-- 24 hours later unless cancelled (0003 #9).
CREATE TABLE period_reopen (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    period          INTEGER NOT NULL,
    reason          TEXT    NOT NULL,
    requested_by    TEXT    NOT NULL,
    requested_at_ns INTEGER NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN
                        ('requested', 'approved', 'declined', 'cancelled')),
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    effective_at_ns INTEGER
) STRICT;
CREATE INDEX period_reopen_entity ON period_reopen (legal_entity_id, period);
CREATE UNIQUE INDEX period_reopen_one_waiting ON period_reopen (legal_entity_id, period)
    WHERE status = 'requested';

-- At most one opening-balance journal per company that isn't sent back.
CREATE UNIQUE INDEX journal_one_opening ON journal (legal_entity_id)
    WHERE source = 'opening' AND status != 'rejected' AND reversed_by_journal_id IS NULL;
