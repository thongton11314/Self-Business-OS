-- Hiring, onboarding and offboarding (#77). A hire request becomes a person, an
-- invite whose access starts on the start date, and an onboarding checklist. A
-- last day ends every grant at local midnight after it and opens an offboarding
-- checklist. Records stay, read-only.

-- The pay asked for is checked against the job title's range when the request
-- is made and is not stored (pay is sensitive; it goes to payroll directly).
CREATE TABLE hire_request (
    id               INTEGER PRIMARY KEY,
    company_id       INTEGER NOT NULL REFERENCES node (id),
    location_id      INTEGER REFERENCES node (id),
    -- A rehire names the existing person; a new hire gets one on approval.
    person_id        INTEGER REFERENCES person (id),
    display_name     TEXT    NOT NULL,
    email            TEXT,
    job_title_id     INTEGER REFERENCES job_title (id),
    role             TEXT    NOT NULL,
    pay_type         TEXT    NOT NULL CHECK (pay_type IN ('hourly', 'salary')),
    -- 1 when the pay is outside the title's range (or it has none): the owner approves.
    needs_owner      INTEGER NOT NULL CHECK (needs_owner IN (0, 1)),
    start_date       TEXT    NOT NULL,
    status           TEXT    NOT NULL
                     CHECK (status IN ('submitted', 'approved', 'rejected', 'cancelled')),
    requested_by     TEXT    NOT NULL,
    requested_at_ns  INTEGER NOT NULL,
    decided_by       TEXT,
    decided_at_ns    INTEGER,
    note             TEXT,
    invite_id        INTEGER REFERENCES staff_invite (id),
    job_id           INTEGER REFERENCES job (id)
) STRICT;
CREATE INDEX hire_request_company ON hire_request (company_id, status);

CREATE TABLE offboarding (
    id               INTEGER PRIMARY KEY,
    person_id        INTEGER NOT NULL REFERENCES person (id),
    last_day         TEXT    NOT NULL,
    reason           TEXT    NOT NULL,
    -- UTC time access ends: local midnight after the last day.
    access_ends_ns   INTEGER NOT NULL,
    recorded_by      TEXT    NOT NULL,
    recorded_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX offboarding_person ON offboarding (person_id, id);

CREATE TABLE hr_task (
    id               INTEGER PRIMARY KEY,
    person_id        INTEGER NOT NULL REFERENCES person (id),
    kind             TEXT    NOT NULL CHECK (kind IN ('onboarding', 'offboarding')),
    item             TEXT    NOT NULL,
    -- 1 for the new hire's own items (details, documents, policies).
    by_new_hire      INTEGER NOT NULL CHECK (by_new_hire IN (0, 1)),
    position         INTEGER NOT NULL,
    done_by          TEXT,
    done_at_ns       INTEGER
) STRICT;
CREATE INDEX hr_task_person ON hr_task (person_id, kind, position);

-- An invite from a hire: access starts on the start date and the person who
-- accepts is linked to the directory record.
ALTER TABLE staff_invite ADD COLUMN grant_valid_from_ns INTEGER;
ALTER TABLE staff_invite ADD COLUMN person_id INTEGER REFERENCES person (id);
