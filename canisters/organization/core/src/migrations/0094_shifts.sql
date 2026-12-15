-- Work schedules and shift reminders (#461, mockup board 59, decision 0059).
-- A shift is a plan: hours still come from the clock. `day` and the minutes are
-- in the place's time zone; the instants are kept for the reminders. A shift
-- that ends at or before it starts runs past midnight.
CREATE TABLE shift (
    id              INTEGER PRIMARY KEY,
    place_id        INTEGER NOT NULL REFERENCES node (id),
    person_id       INTEGER NOT NULL REFERENCES person (id),
    day             TEXT    NOT NULL,
    start_min       INTEGER NOT NULL CHECK (start_min BETWEEN 0 AND 1439),
    end_min         INTEGER NOT NULL CHECK (end_min BETWEEN 0 AND 1439),
    start_ns        INTEGER NOT NULL,
    end_ns          INTEGER NOT NULL CHECK (end_ns > start_ns),
    published       INTEGER NOT NULL DEFAULT 0 CHECK (published IN (0, 1)),
    start_reminded  INTEGER NOT NULL DEFAULT 0 CHECK (start_reminded IN (0, 1)),
    end_reminded    INTEGER NOT NULL DEFAULT 0 CHECK (end_reminded IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;

CREATE INDEX shift_place_day ON shift (place_id, day);
CREATE INDEX shift_person_start ON shift (person_id, start_ns);
CREATE INDEX shift_start ON shift (start_ns);
CREATE INDEX shift_end ON shift (end_ns);
