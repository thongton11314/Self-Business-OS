-- Moving a person to another place (#524, mockup board 63, decision 0070).
-- The old job ends the day before the first day and a new job starts at the new
-- place; this row links the two. Access moves at the new place's local midnight:
-- the old grant's end and the new grant's start are the same instant, and the
-- old end is kept so a move cancelled before its first day puts it back.
CREATE TABLE job_move (
    id               INTEGER PRIMARY KEY,
    person_id        INTEGER NOT NULL REFERENCES person (id),
    from_job_id      INTEGER NOT NULL REFERENCES job (id),
    -- NULL once cancelled: the new job is removed.
    to_job_id        INTEGER REFERENCES job (id),
    from_place_id    INTEGER NOT NULL REFERENCES node (id),
    to_place_id      INTEGER NOT NULL REFERENCES node (id),
    first_day        TEXT    NOT NULL,
    moves_at_ns      INTEGER NOT NULL,
    -- Only for HR and the owner.
    reason           TEXT,
    recorded_by      TEXT    NOT NULL,
    recorded_at_ns   INTEGER NOT NULL,
    cancelled_by     TEXT,
    cancelled_at_ns  INTEGER
) STRICT;
CREATE INDEX job_move_person ON job_move (person_id, id);

CREATE TABLE job_move_grant (
    move_id          INTEGER NOT NULL REFERENCES job_move (id),
    old_grant_id     INTEGER NOT NULL REFERENCES access_grant (id),
    old_valid_to_ns  INTEGER,
    new_grant_id     INTEGER NOT NULL REFERENCES access_grant (id),
    PRIMARY KEY (move_id, old_grant_id)
) STRICT;
