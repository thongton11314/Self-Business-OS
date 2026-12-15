-- Remote and virtual-office teams (#443, decision 0055, mockup boards 53 to 55).
-- How the whole business works: at its own places, remotely (any office is a
-- mailing address), or a mix. No row means 'places', so installs from before
-- this keep every screen as it was.
CREATE TABLE work_style (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    style          TEXT    NOT NULL CHECK (style IN ('places', 'remote', 'mixed')),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;

-- A job is at its place, or remote. A remote job keeps the US state the person
-- works from (payroll taxes) and the time zone its clock-ins, days and weeks
-- are counted in. It still belongs to its place for books and approvals.
ALTER TABLE job ADD COLUMN work_mode TEXT NOT NULL DEFAULT 'onsite'
    CHECK (work_mode IN ('onsite', 'remote'));
ALTER TABLE job ADD COLUMN work_state TEXT;
ALTER TABLE job ADD COLUMN time_zone TEXT;
