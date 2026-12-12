-- Ledger: one per legal entity, every line stamped with its financial unit
-- (design doc "Books", "Modules"; review S4). Amounts are integer cents.
CREATE TABLE account (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    code            TEXT    NOT NULL,
    name            TEXT    NOT NULL,
    account_type    TEXT    NOT NULL CHECK (account_type IN
                        ('asset', 'liability', 'equity', 'revenue', 'expense')),
    status          TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at_ns   INTEGER NOT NULL,
    UNIQUE (legal_entity_id, code)
) STRICT;

CREATE TABLE journal (
    id                  INTEGER PRIMARY KEY,
    legal_entity_id     INTEGER NOT NULL REFERENCES node (id),
    entry_date          TEXT    NOT NULL,           -- YYYY-MM-DD in the company's time zone
    period              INTEGER NOT NULL,           -- YYYYMM of entry_date
    memo                TEXT    NOT NULL DEFAULT '',
    source              TEXT    NOT NULL DEFAULT 'manual',
    status              TEXT    NOT NULL CHECK (status IN
                            ('draft', 'submitted', 'escalated', 'posted', 'rejected')),
    total_cents         INTEGER NOT NULL,
    created_by          TEXT    NOT NULL,
    created_at_ns       INTEGER NOT NULL,
    posted_at_ns        INTEGER,
    reverses_journal_id INTEGER REFERENCES journal (id),
    reversed_by_journal_id INTEGER REFERENCES journal (id)
) STRICT;
CREATE INDEX journal_entity_status ON journal (legal_entity_id, status);
CREATE UNIQUE INDEX journal_reversed_once ON journal (reverses_journal_id)
    WHERE reverses_journal_id IS NOT NULL AND status != 'rejected';

CREATE TABLE journal_line (
    id               INTEGER PRIMARY KEY,
    journal_id       INTEGER NOT NULL REFERENCES journal (id),
    account_id       INTEGER NOT NULL REFERENCES account (id),
    unit_id          INTEGER NOT NULL REFERENCES node (id),
    debit_cents      INTEGER NOT NULL DEFAULT 0 CHECK (debit_cents >= 0),
    credit_cents     INTEGER NOT NULL DEFAULT 0 CHECK (credit_cents >= 0),
    memo             TEXT    NOT NULL DEFAULT '',
    business_line_id INTEGER,
    program_id       INTEGER,
    CHECK ((debit_cents = 0) != (credit_cents = 0))
) STRICT;
CREATE INDEX journal_line_journal ON journal_line (journal_id);
CREATE INDEX journal_line_account ON journal_line (account_id, id);

-- Approvals and sends-back, in order. The maker never appears here.
CREATE TABLE journal_review (
    id          INTEGER PRIMARY KEY,
    journal_id  INTEGER NOT NULL REFERENCES journal (id),
    reviewer    TEXT    NOT NULL,
    decision    TEXT    NOT NULL CHECK (decision IN ('approved', 'escalated', 'rejected')),
    note        TEXT    NOT NULL DEFAULT '',
    at_ns       INTEGER NOT NULL
) STRICT;
CREATE INDEX journal_review_journal ON journal_review (journal_id);

-- Running balances, updated in the same call as posting. Reports read these,
-- never journal lines, so they stay fast at year 3.
CREATE TABLE balance (
    legal_entity_id INTEGER NOT NULL,
    unit_id         INTEGER NOT NULL,
    account_id      INTEGER NOT NULL,
    period          INTEGER NOT NULL,
    debit_cents     INTEGER NOT NULL DEFAULT 0,
    credit_cents    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (legal_entity_id, period, unit_id, account_id)
) STRICT, WITHOUT ROWID;

-- Sparse rollups by business line and program (kept apart so tags don't multiply
-- the main balance rows).
CREATE TABLE tag_balance (
    legal_entity_id INTEGER NOT NULL,
    tag_kind        TEXT    NOT NULL CHECK (tag_kind IN ('line', 'program')),
    tag_id          INTEGER NOT NULL,
    account_id      INTEGER NOT NULL,
    period          INTEGER NOT NULL,
    debit_cents     INTEGER NOT NULL DEFAULT 0,
    credit_cents    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (legal_entity_id, tag_kind, tag_id, period, account_id)
) STRICT, WITHOUT ROWID;

-- Posted journals and their lines are never changed; corrections are reversals.
CREATE TRIGGER journal_line_frozen_update BEFORE UPDATE ON journal_line
WHEN (SELECT status FROM journal WHERE id = OLD.journal_id) = 'posted'
  OR (SELECT status FROM journal WHERE id = NEW.journal_id) = 'posted'
BEGIN SELECT RAISE(ABORT, 'posted journal lines cannot change'); END;
CREATE TRIGGER journal_line_frozen_delete BEFORE DELETE ON journal_line
WHEN (SELECT status FROM journal WHERE id = OLD.journal_id) = 'posted'
BEGIN SELECT RAISE(ABORT, 'posted journal lines cannot change'); END;
CREATE TRIGGER journal_line_frozen_insert BEFORE INSERT ON journal_line
WHEN (SELECT status FROM journal WHERE id = NEW.journal_id) = 'posted'
BEGIN SELECT RAISE(ABORT, 'posted journal lines cannot change'); END;
