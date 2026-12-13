-- Payroll register import (#261; decision 0031, mockup board 25 step 3). After
-- the provider runs payroll, the owner imports its register: what each person
-- was paid for the period. It is checked against the approved period, then
-- posted to the books as one journal per company. Amounts only: no bank
-- accounts or tax IDs.

CREATE TABLE payroll_import (
    id                   INTEGER PRIMARY KEY,
    period_id            INTEGER NOT NULL REFERENCES payroll_period (id),
    -- draft: imported, not posted; posted: in the books; replaced: a later
    -- import took its place (a posted one was reversed first).
    status               TEXT    NOT NULL CHECK (status IN ('draft', 'posted', 'replaced')),
    file_name            TEXT    NOT NULL,
    file_sha256          TEXT    NOT NULL,
    imported_by          TEXT    NOT NULL,
    imported_at_ns       INTEGER NOT NULL,
    -- The posted import this one corrects, if any.
    corrects_import_id   INTEGER REFERENCES payroll_import (id),
    pay_date             TEXT,
    journal_id           INTEGER REFERENCES journal (id),
    reversal_journal_id  INTEGER REFERENCES journal (id),
    posted_by            TEXT,
    posted_at_ns         INTEGER
) STRICT;
CREATE INDEX payroll_import_period ON payroll_import (period_id);
-- At most one draft and one posted import per period.
CREATE UNIQUE INDEX payroll_import_one_draft ON payroll_import (period_id) WHERE status = 'draft';
CREATE UNIQUE INDEX payroll_import_one_posted ON payroll_import (period_id) WHERE status = 'posted';

-- One row per person (several register rows for a person are summed).
-- net_cents is everything paid to the person; cash_pay_cents the part of it
-- paid in cash. All amounts are zero or more.
CREATE TABLE payroll_register_row (
    import_id             INTEGER NOT NULL REFERENCES payroll_import (id),
    person_id             INTEGER NOT NULL REFERENCES person (id),
    provider_id           TEXT    NOT NULL,
    gross_cents           INTEGER NOT NULL,
    cash_tips_cents       INTEGER NOT NULL,
    paycheck_tips_cents   INTEGER NOT NULL,
    reimbursement_cents   INTEGER NOT NULL,
    employee_taxes_cents  INTEGER NOT NULL,
    deductions_cents      INTEGER NOT NULL,
    employer_taxes_cents  INTEGER NOT NULL,
    net_cents             INTEGER NOT NULL,
    cash_pay_cents        INTEGER NOT NULL,
    -- Hours in the register, when it has them (minutes).
    minutes               INTEGER,
    PRIMARY KEY (import_id, person_id)
) STRICT;
