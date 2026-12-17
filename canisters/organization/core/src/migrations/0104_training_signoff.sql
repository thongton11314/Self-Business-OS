-- Training progress and sign-off (#627, decision 0081, boards 112 and 113).
--
-- Who signed off a Show a manager step, when, and their optional note. Only
-- the person, their managers, HR and the owner see it.
ALTER TABLE training_progress ADD COLUMN signed_by TEXT;
ALTER TABLE training_progress ADD COLUMN signed_at_ns INTEGER;
ALTER TABLE training_progress ADD COLUMN note TEXT;

-- The last Remind a manager sent, so a copy is reminded at most once a day.
ALTER TABLE training_assignment ADD COLUMN reminded_at_ns INTEGER;

-- Refresher reminders already sent for a copy: 60, 30 and 7 days before it is
-- due, and 0 on the day it lapses. Never sent twice, even after an upgrade.
CREATE TABLE training_refresher_sent (
    assignment_id INTEGER NOT NULL REFERENCES training_assignment (id),
    days_before   INTEGER NOT NULL CHECK (days_before IN (0, 7, 30, 60)),
    sent_at_ns    INTEGER NOT NULL,
    PRIMARY KEY (assignment_id, days_before)
) STRICT;
