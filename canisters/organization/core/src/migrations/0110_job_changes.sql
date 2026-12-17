-- Pay and job changes with a date they take effect (#589, decision 0075,
-- board 96). Pay figures are never stored in the clear: the requested pay is
-- sealed in the browser to the company's HR key, and on approval HR's browser
-- seals the person's full record with the new pay, which the hourly run writes
-- at local midnight on the effective date.
CREATE TABLE job_change (
    id                     INTEGER PRIMARY KEY,
    person_id              INTEGER NOT NULL REFERENCES person (id),
    job_id                 INTEGER NOT NULL REFERENCES job (id),
    company_id             INTEGER NOT NULL REFERENCES node (id),
    kind                   TEXT    NOT NULL CHECK (kind IN ('pay', 'title', 'pay_type', 'promotion')),
    -- YYYY-MM-DD, in the job's place's time zone.
    effective_date         TEXT    NOT NULL,
    reason                 TEXT    NOT NULL,
    new_title_id           INTEGER REFERENCES job_title (id),
    new_pay_type           TEXT    CHECK (new_pay_type IN ('hourly', 'salary')),
    -- The requested pay ({pay_cents, pay_per}) sealed to the HR key.
    pay_hr_version         INTEGER,
    pay_ciphertext         BLOB,
    -- inside or outside the title's range; none when pay doesn't change.
    band                   TEXT    NOT NULL CHECK (band IN ('inside', 'outside', 'none')),
    needs_owner            INTEGER NOT NULL CHECK (needs_owner IN (0, 1)),
    backdated              INTEGER NOT NULL CHECK (backdated IN (0, 1)),
    status                 TEXT    NOT NULL
                           CHECK (status IN ('waiting', 'approved', 'rejected', 'cancelled', 'applied', 'dropped')),
    requested_by           TEXT    NOT NULL,
    requested_at_ns        INTEGER NOT NULL,
    decided_by             TEXT,
    decided_at_ns          INTEGER,
    note                   TEXT,
    -- On approval of a pay change: the person's sealed record with the new
    -- pay (both copies), and the save it was built on.
    apply_hr_version       INTEGER,
    apply_hr_ciphertext    BLOB,
    apply_self_ciphertext  BLOB,
    apply_base_ns          INTEGER,
    -- {from, to} sealed to the HR key, for the person's history.
    history_ciphertext     BLOB,
    applied_at_ns          INTEGER
) STRICT;
CREATE INDEX job_change_person ON job_change (person_id, effective_date);
CREATE INDEX job_change_status ON job_change (status, effective_date);
