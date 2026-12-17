-- Shift requests and open shifts (#595, mockup boards 97, 99 and 100,
-- decision 0077). Staff ask for a shift, or for an open shift a manager posted;
-- someone who manages time at the place approves it from Tasks or sends it
-- back. The person can remind the approvers; the hourly run reminds them too.

-- A shift nobody has yet, that people at the place can ask for. `day` and the
-- minutes are in the place's time zone, as for `shift`.
CREATE TABLE open_shift (
    id              INTEGER PRIMARY KEY,
    place_id        INTEGER NOT NULL REFERENCES node (id),
    day             TEXT    NOT NULL,
    start_min       INTEGER NOT NULL CHECK (start_min BETWEEN 0 AND 1439),
    end_min         INTEGER NOT NULL CHECK (end_min BETWEEN 0 AND 1439),
    start_ns        INTEGER NOT NULL,
    end_ns          INTEGER NOT NULL CHECK (end_ns > start_ns),
    note            TEXT,
    -- The shift made when someone's request was approved.
    filled_shift_id INTEGER REFERENCES shift (id),
    removed         INTEGER NOT NULL DEFAULT 0 CHECK (removed IN (0, 1)),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL
) STRICT;

CREATE INDEX open_shift_place_start ON open_shift (place_id, start_ns);

-- A person's request for a shift: any day and time (`open_shift_id` NULL) or an
-- open shift.
CREATE TABLE shift_request (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    place_id        INTEGER NOT NULL REFERENCES node (id),
    open_shift_id   INTEGER REFERENCES open_shift (id),
    day             TEXT    NOT NULL,
    start_min       INTEGER NOT NULL CHECK (start_min BETWEEN 0 AND 1439),
    end_min         INTEGER NOT NULL CHECK (end_min BETWEEN 0 AND 1439),
    start_ns        INTEGER NOT NULL,
    end_ns          INTEGER NOT NULL CHECK (end_ns > start_ns),
    note            TEXT,
    status          TEXT    NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'approved', 'sent_back', 'cancelled', 'expired', 'filled')),
    answer          TEXT,
    shift_id        INTEGER REFERENCES shift (id),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    -- The person's last Remind; the hourly run's reminder and the owner's task.
    reminded_at_ns  INTEGER,
    auto_reminded   INTEGER NOT NULL DEFAULT 0 CHECK (auto_reminded IN (0, 1)),
    owner_told      INTEGER NOT NULL DEFAULT 0 CHECK (owner_told IN (0, 1))
) STRICT;

CREATE INDEX shift_request_person ON shift_request (person_id, created_at_ns);
CREATE INDEX shift_request_pending ON shift_request (status, place_id);
CREATE INDEX shift_request_open ON shift_request (open_shift_id);
