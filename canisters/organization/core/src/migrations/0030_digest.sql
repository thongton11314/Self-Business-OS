-- Monday digest (#103; design doc "Weekly digest"). One schedule for the
-- organization, and a record of what was sent so each person gets one digest
-- per local date.
CREATE TABLE digest_setting (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    enabled        INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    -- 0 is Monday.
    weekday        INTEGER NOT NULL CHECK (weekday BETWEEN 0 AND 6),
    hour           INTEGER NOT NULL CHECK (hour BETWEEN 0 AND 23),
    app_origin     TEXT,
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;

CREATE TABLE digest_sent (
    principal   TEXT    NOT NULL,
    local_date  TEXT    NOT NULL,
    sent_at_ns  INTEGER NOT NULL,
    PRIMARY KEY (principal, local_date)
) STRICT, WITHOUT ROWID;
