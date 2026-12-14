-- Budget versus actual (#312; decision 0035, mockup board 32). The owner's
-- thresholds for over-budget alerts and the location health dot, and one row
-- per location, category and month that went over, so the alert and the
-- location manager's task come once a month, not once a day.
CREATE TABLE budget_alert_setting (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    over_pct      INTEGER NOT NULL DEFAULT 10 CHECK (over_pct BETWEEN 1 AND 100),
    amber_pts     INTEGER NOT NULL DEFAULT 5 CHECK (amber_pts BETWEEN 1 AND 50),
    red_pts       INTEGER NOT NULL DEFAULT 10 CHECK (red_pts BETWEEN 1 AND 100),
    updated_by    TEXT,
    updated_at_ns INTEGER,
    CHECK (red_pts > amber_pts)
) STRICT;
INSERT INTO budget_alert_setting (id) VALUES (1);

CREATE TABLE budget_alert (
    unit_id       INTEGER NOT NULL REFERENCES node (id),
    account_id    INTEGER NOT NULL REFERENCES account (id),
    period        INTEGER NOT NULL,
    actual_cents  INTEGER NOT NULL,
    budget_cents  INTEGER NOT NULL,
    at_ns         INTEGER NOT NULL,
    note          TEXT    NOT NULL DEFAULT '',
    note_by       TEXT,
    note_at_ns    INTEGER,
    PRIMARY KEY (unit_id, account_id, period)
) STRICT;
CREATE INDEX budget_alert_period ON budget_alert (period);
