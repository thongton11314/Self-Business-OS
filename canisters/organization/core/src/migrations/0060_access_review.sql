-- Quarterly access review (#289; decision 0003 #10). Every 90 days the owner
-- goes through every grant in force and keeps or removes each one.
CREATE TABLE access_review (
    id               INTEGER PRIMARY KEY,
    completed_at_ns  INTEGER NOT NULL,
    completed_by     TEXT    NOT NULL,
    kept             INTEGER NOT NULL,
    removed          INTEGER NOT NULL
) STRICT;

-- One reminder email per due date.
CREATE TABLE access_review_reminder (
    due_ns      INTEGER PRIMARY KEY,
    sent_at_ns  INTEGER NOT NULL
) STRICT;
