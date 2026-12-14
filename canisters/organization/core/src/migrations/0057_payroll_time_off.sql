-- Paid time off in a pay period (#275; decision 0031, mockup board 25). The
-- owner or HR adds vacation, sick or holiday hours per person before the period
-- is approved; the export carries them to the payroll provider. Balances and
-- accruals stay with the provider.
CREATE TABLE payroll_time_off (
    id             INTEGER PRIMARY KEY,
    company_id     INTEGER NOT NULL REFERENCES node (id),
    -- The first day of the pay period (YYYY-MM-DD).
    period_start   TEXT    NOT NULL,
    person_id      INTEGER NOT NULL REFERENCES person (id),
    kind           TEXT    NOT NULL CHECK (kind IN ('vacation', 'sick', 'holiday')),
    minutes        INTEGER NOT NULL CHECK (minutes > 0),
    note           TEXT    NOT NULL DEFAULT '',
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL
) STRICT;
CREATE INDEX payroll_time_off_period ON payroll_time_off (company_id, period_start);
