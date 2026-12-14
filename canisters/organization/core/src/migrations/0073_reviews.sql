-- Periodic location reviews (#317): the owner sets the checklist and how often;
-- system checks tick themselves; an overseer of the location ticks the rest and
-- signs off, which locks the review.
CREATE TABLE review_setting (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    frequency      TEXT    NOT NULL CHECK (frequency IN ('monthly', 'quarterly')),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;
INSERT INTO review_setting (id, frequency, updated_by, updated_at_ns) VALUES (1, 'monthly', 'system', 0);

-- The checklist. System checks: drawers, receipts, bank, timesheets.
CREATE TABLE review_check (
    id             INTEGER PRIMARY KEY,
    position       INTEGER NOT NULL,
    kind           TEXT    NOT NULL CHECK (kind IN ('drawers', 'receipts', 'bank', 'timesheets', 'manual')),
    label          TEXT    NOT NULL,
    active         INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1))
) STRICT;
INSERT INTO review_check (position, kind, label) VALUES
    (1, 'drawers', 'Cash drawers balanced every day'),
    (2, 'receipts', 'Every expense has a receipt'),
    (3, 'bank', 'Bank reconciled for last month'),
    (4, 'timesheets', 'Timesheets approved'),
    (5, 'manual', 'Safety walk-through done'),
    (6, 'manual', 'Over-budget lines explained');

-- One review per location and period ('2027-12' or '2027-Q4').
CREATE TABLE review (
    id             INTEGER PRIMARY KEY,
    unit_id        INTEGER NOT NULL REFERENCES node (id),
    period         TEXT    NOT NULL,
    starts_on      TEXT    NOT NULL,
    due_date       TEXT    NOT NULL,
    status         TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'signed')),
    -- Free text (data map: free text).
    notes          TEXT    NOT NULL DEFAULT '',
    signed_by      TEXT,
    signed_at_ns   INTEGER,
    escalation     INTEGER NOT NULL DEFAULT 0 CHECK (escalation BETWEEN 0 AND 2),
    created_at_ns  INTEGER NOT NULL,
    UNIQUE (unit_id, period)
) STRICT;
CREATE INDEX review_open ON review (status, due_date);

-- The review's own copy of the checklist, so a changed checklist leaves open
-- reviews as they were. System results are kept at sign-off.
CREATE TABLE review_item (
    review_id      INTEGER NOT NULL REFERENCES review (id),
    position       INTEGER NOT NULL,
    kind           TEXT    NOT NULL,
    label          TEXT    NOT NULL,
    done           INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    detail         TEXT    NOT NULL DEFAULT '',
    done_by        TEXT,
    done_at_ns     INTEGER,
    PRIMARY KEY (review_id, position)
) STRICT, WITHOUT ROWID;
