-- Training programs (#625, decision 0081, boards 107 to 109).
--
-- A program has versions. The newest version not yet published is the draft;
-- each version holds the whole plan (title, who it's for, due rules, steps and
-- quiz questions) as JSON, so a published version never changes. The program
-- row and its targets mirror the live version (or the first draft before it is
-- ever published), for lists and automatic assignment.
CREATE TABLE training_program (
    id              INTEGER PRIMARY KEY,
    title           TEXT    NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('draft', 'published', 'archived')),
    -- Who made it: 2 owner or Global Admin, 1 HR, 0 a location manager. Only
    -- someone at the same level or above edits it.
    level           INTEGER NOT NULL CHECK (level IN (0, 1, 2)),
    live_version    INTEGER NOT NULL DEFAULT 0,
    due_new_days    INTEGER,
    due_fixed       TEXT,
    repeat_months   INTEGER,
    template        TEXT,
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
);

-- Who the live version is for: any of these companies, places and titles
-- (an empty kind means all of it).
CREATE TABLE training_target (
    program_id INTEGER NOT NULL REFERENCES training_program (id),
    kind       TEXT    NOT NULL CHECK (kind IN ('company', 'place', 'title')),
    ref_id     INTEGER NOT NULL,
    PRIMARY KEY (program_id, kind, ref_id)
);

CREATE TABLE training_version (
    program_id      INTEGER NOT NULL REFERENCES training_program (id),
    version         INTEGER NOT NULL,
    plan            TEXT    NOT NULL,
    saved_by        TEXT    NOT NULL,
    saved_at_ns     INTEGER NOT NULL,
    published_by    TEXT,
    published_at_ns INTEGER,
    -- 'fix': people who finished keep it; 'again': everyone does it again.
    mode            TEXT CHECK (mode IN ('fix', 'again')),
    PRIMARY KEY (program_id, version)
);

-- One person's copy of a program. Finished and closed ones stay on record; at
-- most one is open per person and program.
CREATE TABLE training_assignment (
    id                INTEGER PRIMARY KEY,
    program_id        INTEGER NOT NULL REFERENCES training_program (id),
    person_id         INTEGER NOT NULL REFERENCES person (id),
    version           INTEGER NOT NULL,
    reason            TEXT    NOT NULL CHECK (reason IN ('publish', 'again', 'job', 'repeat')),
    due_date          TEXT    NOT NULL,
    assigned_at_ns    INTEGER NOT NULL,
    completed_at_ns   INTEGER,
    completed_version INTEGER,
    closed_at_ns      INTEGER
);
CREATE UNIQUE INDEX training_assignment_open
    ON training_assignment (program_id, person_id)
    WHERE completed_at_ns IS NULL AND closed_at_ns IS NULL;
CREATE INDEX training_assignment_person ON training_assignment (person_id);
