-- Clock in and out with client or project tags (#81; design doc module 6 and
-- "Decisions from the experience review", decision 0014 cash tips, mockup board 5).
-- One row per stretch of work. Times are UTC nanoseconds; screens show them in
-- the place's time zone. An entry made from a phone that was offline keeps the
-- device's time and is flagged.
CREATE TABLE time_entry (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    job_id          INTEGER NOT NULL REFERENCES job (id),
    place_id        INTEGER NOT NULL REFERENCES node (id),
    started_at_ns   INTEGER NOT NULL,
    ended_at_ns     INTEGER,
    -- The client this time is for. Clients arrive with invoices (#86), which
    -- check the id; until then time is tagged by project.
    client_id       INTEGER,
    project         TEXT,
    -- Entered at clock-out; they belong to the person, not the drawer (0014).
    cash_tips_cents INTEGER NOT NULL DEFAULT 0 CHECK (cash_tips_cents >= 0),
    -- The start or end came from the device's clock while offline.
    offline         INTEGER NOT NULL DEFAULT 0 CHECK (offline IN (0, 1)),
    note            TEXT,
    created_by      TEXT    NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    CHECK (ended_at_ns IS NULL OR ended_at_ns > started_at_ns)
) STRICT;
-- Nobody is clocked in twice.
CREATE UNIQUE INDEX time_entry_open ON time_entry (person_id) WHERE ended_at_ns IS NULL;
CREATE INDEX time_entry_person ON time_entry (person_id, started_at_ns);
CREATE INDEX time_entry_place ON time_entry (place_id, started_at_ns);

-- Where a tag is required at clock-out: a place, or a job title anywhere.
CREATE TABLE time_tag_rule (
    scope           TEXT    NOT NULL CHECK (scope IN ('place', 'job_title')),
    scope_id        INTEGER NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    PRIMARY KEY (scope, scope_id)
) STRICT;
