-- Shift swaps and give-aways (#596, mockup boards 97 and 100, decision 0077).
-- A person swaps a published shift with a coworker's or gives it away: to a
-- named coworker, who accepts or declines, or to anyone at the place, which
-- posts it as an open shift. Someone who manages time at the place (never one
-- of the two people) approves before the schedule changes.
--
-- The shifts are copied as they were when asked (`from_*`, `to_*`), so a shift
-- changed or removed while waiting closes the swap as out of date.
CREATE TABLE shift_swap (
    id              INTEGER PRIMARY KEY,
    kind            TEXT    NOT NULL CHECK (kind IN ('swap', 'give_away')),
    place_id        INTEGER NOT NULL REFERENCES node (id),
    from_person     INTEGER NOT NULL REFERENCES person (id),
    from_shift      INTEGER NOT NULL,
    from_day        TEXT    NOT NULL,
    from_start_min  INTEGER NOT NULL,
    from_end_min    INTEGER NOT NULL,
    from_start_ns   INTEGER NOT NULL,
    from_end_ns     INTEGER NOT NULL,
    -- NULL: given to anyone at the place.
    to_person       INTEGER REFERENCES person (id),
    -- The coworker's shift in a swap.
    to_shift        INTEGER,
    to_day          TEXT,
    to_start_min    INTEGER,
    to_end_min      INTEGER,
    to_start_ns     INTEGER,
    to_end_ns       INTEGER,
    -- The open shift posted for "anyone" or "Offer to someone else".
    open_shift_id   INTEGER REFERENCES open_shift (id),
    note            TEXT,
    status          TEXT    NOT NULL
        CHECK (status IN ('asking', 'declined', 'pending', 'offered', 'approved',
                          'sent_back', 'cancelled', 'out_of_date', 'expired')),
    answer          TEXT,
    accepted_at_ns  INTEGER,
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    reminded_at_ns  INTEGER,
    auto_reminded   INTEGER NOT NULL DEFAULT 0 CHECK (auto_reminded IN (0, 1)),
    owner_told      INTEGER NOT NULL DEFAULT 0 CHECK (owner_told IN (0, 1))
) STRICT;

CREATE INDEX shift_swap_from ON shift_swap (from_person, created_at_ns);
CREATE INDEX shift_swap_to ON shift_swap (to_person, status);
CREATE INDEX shift_swap_open ON shift_swap (status, place_id);
CREATE INDEX shift_swap_open_shift ON shift_swap (open_shift_id);
