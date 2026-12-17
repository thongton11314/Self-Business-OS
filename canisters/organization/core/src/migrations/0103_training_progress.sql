-- Doing training on the phone (#626, decision 0081, boards 110 and 111).
--
-- One row per step a person has reached in their copy: done, waiting for a
-- manager's sign-off (Show a manager), a quiz tried but not passed yet, or a
-- quiz locked after its last try until a manager resets it. Steps are counted from 0 in the copy's version.
CREATE TABLE training_progress (
    assignment_id INTEGER NOT NULL REFERENCES training_assignment (id),
    step          INTEGER NOT NULL,
    state         TEXT    NOT NULL CHECK (state IN ('done', 'waiting', 'tried', 'locked')),
    tries         INTEGER NOT NULL DEFAULT 0,
    score         INTEGER,
    updated_at_ns INTEGER NOT NULL,
    PRIMARY KEY (assignment_id, step)
);

-- Every quiz try, with the answers picked: seen only by the person, their
-- managers, HR and the owner.
CREATE TABLE training_attempt (
    id            INTEGER PRIMARY KEY,
    assignment_id INTEGER NOT NULL REFERENCES training_assignment (id),
    step          INTEGER NOT NULL,
    answers       TEXT    NOT NULL,
    score         INTEGER NOT NULL,
    passed        INTEGER NOT NULL,
    at_ns         INTEGER NOT NULL
);
CREATE INDEX training_attempt_copy ON training_attempt (assignment_id, step);

-- When the person first opened their copy, and whether they were clocked in
-- then: training started on the clock is work time already; otherwise the
-- minutes go to the manager as a time fix when it's finished.
ALTER TABLE training_assignment ADD COLUMN started_at_ns INTEGER;
ALTER TABLE training_assignment ADD COLUMN started_on_clock INTEGER;
ALTER TABLE training_assignment ADD COLUMN time_fix_id INTEGER;
