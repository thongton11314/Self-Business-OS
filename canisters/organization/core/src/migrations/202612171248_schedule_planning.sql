-- Planning the week (#598, mockup boards 97, 98 and 99, decision 0077): breaks,
-- repeats, notes and confirmations on shifts, each place's rules for requests
-- and reminders, its usual need per weekday and its closed days.

-- Unpaid break in minutes, the batch a repeating shift came from (the first
-- shift's id), a note for the person, and the person's answer once published:
-- when they confirmed, or what they said is wrong.
ALTER TABLE shift ADD COLUMN break_min INTEGER NOT NULL DEFAULT 0 CHECK (break_min BETWEEN 0 AND 240);
ALTER TABLE shift ADD COLUMN repeat_id INTEGER;
ALTER TABLE shift ADD COLUMN note TEXT;
ALTER TABLE shift ADD COLUMN confirmed_at_ns INTEGER;
ALTER TABLE shift ADD COLUMN problem TEXT;

-- One row per place that changed a rule; a place without one uses the defaults.
CREATE TABLE schedule_rule (
    place_id            INTEGER PRIMARY KEY REFERENCES node (id),
    open_requests       INTEGER NOT NULL DEFAULT 1 CHECK (open_requests IN (0, 1)),
    any_requests        INTEGER NOT NULL DEFAULT 1 CHECK (any_requests IN (0, 1)),
    swaps_need_ok       INTEGER NOT NULL DEFAULT 1 CHECK (swaps_need_ok IN (0, 1)),
    close_hours         INTEGER NOT NULL DEFAULT 24 CHECK (close_hours BETWEEN 1 AND 168),
    remind_after_hours  INTEGER NOT NULL DEFAULT 24 CHECK (remind_after_hours BETWEEN 1 AND 168),
    -- Remind the planners to publish next week by this weekday (0 = Monday)
    -- and minute, in the place's time zone; NULL: no reminder.
    publish_by_dow      INTEGER CHECK (publish_by_dow BETWEEN 0 AND 6),
    publish_by_min      INTEGER CHECK (publish_by_min BETWEEN 0 AND 1439),
    -- The Monday of the week the reminder last ran for.
    publish_told_week   TEXT,
    -- People usually needed on the floor, Monday first, comma-separated; 0: not set.
    usual_need          TEXT    NOT NULL DEFAULT '0,0,0,0,0,0,0',
    updated_by          TEXT    NOT NULL,
    updated_at_ns       INTEGER NOT NULL
) STRICT;

-- Days a place is closed (holidays): hatched on the planner, no shifts.
CREATE TABLE place_closed_day (
    place_id  INTEGER NOT NULL REFERENCES node (id),
    day       TEXT    NOT NULL,
    name      TEXT    NOT NULL,
    PRIMARY KEY (place_id, day)
) STRICT;

-- The planner's last "please confirm" nudge per person and week.
CREATE TABLE schedule_confirm_nudge (
    place_id        INTEGER NOT NULL REFERENCES node (id),
    person_id       INTEGER NOT NULL REFERENCES person (id),
    week_start      TEXT    NOT NULL,
    reminded_at_ns  INTEGER NOT NULL,
    PRIMARY KEY (place_id, person_id, week_start)
) STRICT;
