-- Team directory and job records (#76; design doc "People and HR", mockup board 12).
-- A person is a member of the team; a job places them at a company, and optionally
-- one of its locations, with a title, manager, start date and pay type. Someone
-- at two locations has two jobs. Jobs end, they are never deleted.
-- Sensitive fields (salary, date of birth, home address) arrive with vetKeys (#78).
CREATE TABLE person (
    id              INTEGER PRIMARY KEY,
    -- Internet Identity principal once the person signs in; NULL until linked.
    principal       TEXT    UNIQUE,
    display_name    TEXT    NOT NULL,
    work_email      TEXT,
    work_phone      TEXT,
    -- Personal: HR and the person only.
    legal_name      TEXT,
    emergency_name  TEXT,
    emergency_phone TEXT,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;

CREATE TABLE job (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    company_id      INTEGER NOT NULL REFERENCES node (id),
    -- NULL: works for the company as a whole.
    location_id     INTEGER REFERENCES node (id),
    job_title_id    INTEGER REFERENCES job_title (id),
    manager_id      INTEGER REFERENCES person (id),
    start_date      TEXT    NOT NULL,
    -- Last day worked; NULL while the job is open.
    end_date        TEXT,
    pay_type        TEXT    NOT NULL CHECK (pay_type IN ('hourly', 'salary')),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    CHECK (end_date IS NULL OR end_date >= start_date)
) STRICT;
CREATE INDEX job_person ON job (person_id);
CREATE INDEX job_place ON job (company_id, location_id);
CREATE INDEX job_manager ON job (manager_id);

-- Each signed-in user's own settings, whether or not they are in the directory.
CREATE TABLE user_pref (
    principal       TEXT    PRIMARY KEY NOT NULL,
    language        TEXT    NOT NULL CHECK (language IN ('en', 'vi')),
    theme           TEXT    NOT NULL CHECK (theme IN ('system', 'light', 'dark')),
    -- NULL: show times in each place's own time zone.
    time_zone       TEXT,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
