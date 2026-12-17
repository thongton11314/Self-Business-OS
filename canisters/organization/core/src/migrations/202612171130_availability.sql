-- When each person can work (#597, mockup board 101, decision 0077). One row
-- per version: the person asks for a change from a date and someone who
-- manages time at their place approves it, or a manager sets it directly. The
-- approved version with the latest start on or before a day is the one in
-- force. Outside availability is a warning on the planner, never a refusal.

CREATE TABLE availability (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    -- First local day it applies, YYYY-MM-DD.
    effective_from  TEXT    NOT NULL,
    -- Monday to Sunday, comma separated: "any", "off", or "start-end" minutes
    -- (an end at or before the start runs past midnight).
    days            TEXT    NOT NULL,
    max_week_min    INTEGER CHECK (max_week_min IS NULL OR max_week_min BETWEEN 0 AND 10080),
    open_alerts     INTEGER NOT NULL DEFAULT 1 CHECK (open_alerts IN (0, 1)),
    note            TEXT,
    status          TEXT    NOT NULL CHECK (status IN ('pending', 'approved', 'sent_back', 'cancelled')),
    answer          TEXT,
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    reminded_at_ns  INTEGER,
    auto_reminded   INTEGER NOT NULL DEFAULT 0 CHECK (auto_reminded IN (0, 1)),
    owner_told      INTEGER NOT NULL DEFAULT 0 CHECK (owner_told IN (0, 1))
) STRICT;

CREATE INDEX availability_person ON availability (person_id, status, effective_from);
CREATE INDEX availability_pending ON availability (status) WHERE status = 'pending';
