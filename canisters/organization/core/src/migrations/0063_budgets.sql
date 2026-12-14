-- Budgets by month (#311; decision 0035, mockup board 31). One budget per
-- office or location and fiscal year, in versions: a location manager drafts,
-- the owner approves. An approved version is locked; a change starts the next
-- version. A company's budget is the sum of its units' approved budgets.
CREATE TABLE budget (
    id              INTEGER PRIMARY KEY,
    unit_id         INTEGER NOT NULL REFERENCES node (id),
    -- Calendar year the fiscal year starts in.
    year            INTEGER NOT NULL,
    version         INTEGER NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN
                        ('draft', 'submitted', 'returned', 'approved', 'superseded')),
    note            TEXT    NOT NULL DEFAULT '',
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    submitted_by    TEXT,
    submitted_at_ns INTEGER,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    UNIQUE (unit_id, year, version)
) STRICT;
-- At most one version open for changes per unit and year.
CREATE UNIQUE INDEX budget_one_open ON budget (unit_id, year)
    WHERE status IN ('draft', 'submitted', 'returned');

-- Amounts by revenue or expense account and month (YYYYMM), in cents.
CREATE TABLE budget_line (
    budget_id    INTEGER NOT NULL REFERENCES budget (id),
    account_id   INTEGER NOT NULL REFERENCES account (id),
    period       INTEGER NOT NULL,
    amount_cents INTEGER NOT NULL CHECK (amount_cents >= 0),
    PRIMARY KEY (budget_id, account_id, period)
) STRICT, WITHOUT ROWID;

-- Approved budgets are never changed.
CREATE TRIGGER budget_line_locked_insert BEFORE INSERT ON budget_line
WHEN (SELECT status FROM budget WHERE id = NEW.budget_id) IN ('approved', 'superseded')
BEGIN SELECT RAISE(ABORT, 'approved budgets cannot change'); END;
CREATE TRIGGER budget_line_locked_update BEFORE UPDATE ON budget_line
WHEN (SELECT status FROM budget WHERE id = OLD.budget_id) IN ('approved', 'superseded')
BEGIN SELECT RAISE(ABORT, 'approved budgets cannot change'); END;
CREATE TRIGGER budget_line_locked_delete BEFORE DELETE ON budget_line
WHEN (SELECT status FROM budget WHERE id = OLD.budget_id) IN ('approved', 'superseded')
BEGIN SELECT RAISE(ABORT, 'approved budgets cannot change'); END;
