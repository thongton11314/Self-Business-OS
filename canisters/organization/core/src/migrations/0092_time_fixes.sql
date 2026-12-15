-- Forgotten punches (#459, mockup board 58): the clock rules a place follows,
-- the fixes staff ask for, and undo for a mistap.

-- Clock rules for a place and the places below it. NULL keeps the default:
-- clock out after 12 hours (#460), flag more than 6 punches in a day, fixes up
-- to 7 days back.
CREATE TABLE clock_rule (
    node_id INTEGER PRIMARY KEY REFERENCES node(id),
    auto_out_hours INTEGER CHECK (auto_out_hours BETWEEN 4 AND 24),
    busy_punches INTEGER CHECK (busy_punches BETWEEN 2 AND 50),
    fix_days INTEGER CHECK (fix_days BETWEEN 1 AND 31),
    updated_by TEXT NOT NULL,
    updated_at_ns INTEGER NOT NULL
);

-- A fix a person asks for: new times for one of their entries, or a shift they
-- didn't clock at all. Their manager approves it or sends it back.
CREATE TABLE time_fix (
    id INTEGER PRIMARY KEY,
    person_id INTEGER NOT NULL REFERENCES person(id),
    job_id INTEGER NOT NULL REFERENCES job(id),
    place_id INTEGER NOT NULL REFERENCES node(id),
    entry_id INTEGER REFERENCES time_entry(id),
    start_ns INTEGER,
    end_ns INTEGER,
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'approved', 'sent_back', 'cancelled')),
    note TEXT,
    created_by TEXT NOT NULL,
    created_at_ns INTEGER NOT NULL,
    decided_by TEXT,
    decided_at_ns INTEGER,
    CHECK (start_ns IS NOT NULL OR end_ns IS NOT NULL)
);
CREATE INDEX time_fix_person ON time_fix (person_id, created_at_ns);
CREATE INDEX time_fix_pending ON time_fix (status, place_id);
