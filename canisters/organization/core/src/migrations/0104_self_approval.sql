-- A second person checks the books only when there is one (decision 0083, #643).

-- Each approval a sole bookkeeper gave their own work: listed on Settings ›
-- Approvals and in the month's CPA package. The audit trail has the same
-- event (`books.self_approve`); this table keeps the lookups off the audit
-- trail's millions of rows.
CREATE TABLE books_self_approval (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    what            TEXT    NOT NULL CHECK (what IN ('journal', 'bank_rule', 'imported_line', 'reconciliation')),
    record          TEXT    NOT NULL,
    -- YYYYMM the entry belongs to: the journal's period or the reconciled
    -- month; the approval's own month for rules and lines.
    period          INTEGER NOT NULL,
    actor           TEXT    NOT NULL,
    at_ns           INTEGER NOT NULL
) STRICT;
CREATE INDEX books_self_approval_entity_period ON books_self_approval (legal_entity_id, period);
CREATE INDEX books_self_approval_entity_at ON books_self_approval (legal_entity_id, at_ns);

-- Whether each company's checks were on when the hourly check last looked.
-- No row: never looked, taken as on (the rule before 0083).
CREATE TABLE books_checks (
    legal_entity_id INTEGER PRIMARY KEY REFERENCES node (id),
    second_person   INTEGER NOT NULL CHECK (second_person IN (0, 1)),
    changed_at_ns   INTEGER NOT NULL
) STRICT;
