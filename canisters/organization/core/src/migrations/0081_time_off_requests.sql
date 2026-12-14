-- Time-off requests from staff (#396; decision 0046 Q4, mockup board 51).
-- A person asks for days off; their manager, HR or the owner approves or sends
-- it back. Approved vacation and sick days become payroll time off (#275) in the
-- pay periods they fall in, weekdays only; unpaid days are recorded here only.
-- No balances or accruals.
CREATE TABLE time_off_request (
    id               INTEGER PRIMARY KEY,
    person_id        INTEGER NOT NULL REFERENCES person (id),
    company_id       INTEGER NOT NULL REFERENCES node (id),
    -- The place of the person's job, for who approves; the company when none.
    place_id         INTEGER NOT NULL REFERENCES node (id),
    first_day        TEXT    NOT NULL,
    last_day         TEXT    NOT NULL,
    kind             TEXT    NOT NULL CHECK (kind IN ('vacation', 'sick', 'unpaid')),
    minutes_per_day  INTEGER NOT NULL CHECK (minutes_per_day BETWEEN 15 AND 720),
    note             TEXT    NOT NULL DEFAULT '',
    status           TEXT    NOT NULL CHECK (status IN ('waiting', 'approved', 'sent_back', 'cancelled')),
    requested_by     TEXT    NOT NULL,
    requested_at_ns  INTEGER NOT NULL,
    decided_by       TEXT,
    decided_at_ns    INTEGER,
    reason           TEXT,
    CHECK (last_day >= first_day)
) STRICT;
CREATE INDEX time_off_request_person ON time_off_request (person_id, first_day);
CREATE INDEX time_off_request_waiting ON time_off_request (status, requested_at_ns);

-- Which request an approved payroll entry came from (NULL: added by hand).
ALTER TABLE payroll_time_off ADD COLUMN request_id INTEGER REFERENCES time_off_request (id);
