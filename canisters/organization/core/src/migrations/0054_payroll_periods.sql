-- Pay periods and the payroll dashboard (#259; decision 0031, mockup board 25).
-- Business OS shows each period's approved hours, overtime and cash tips; the
-- owner approves it, exports a file for the payroll provider (#260) and imports
-- the provider's register afterwards (#261). Pay rates, taxes and bank details
-- stay with the provider.

-- How often each company pays. Periods are worked out from this, and only
-- approved ones are stored.
CREATE TABLE pay_schedule (
    company_id     INTEGER PRIMARY KEY REFERENCES node (id),
    kind           TEXT    NOT NULL CHECK (kind IN ('weekly', 'biweekly', 'semimonthly', 'monthly')),
    -- A first day of a period (YYYY-MM-DD), for weekly and every two weeks.
    anchor_date    TEXT,
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;

CREATE TABLE payroll_period (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL REFERENCES node (id),
    start_date      TEXT    NOT NULL,
    end_date        TEXT    NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('approved', 'exported')),
    approved_by     TEXT    NOT NULL,
    approved_at_ns  INTEGER NOT NULL,
    exported_by     TEXT,
    exported_at_ns  INTEGER,
    UNIQUE (company_id, start_date),
    CHECK (end_date >= start_date)
) STRICT;

-- What a period pays: its own time (origin = the period) and changes to earlier
-- approved periods found when it was approved (origin = that period). What an
-- earlier period has been paid is the sum of the lines with its origin.
CREATE TABLE payroll_line (
    period_id         INTEGER NOT NULL REFERENCES payroll_period (id),
    person_id         INTEGER NOT NULL REFERENCES person (id),
    place_id          INTEGER NOT NULL REFERENCES node (id),
    origin_period_id  INTEGER NOT NULL REFERENCES payroll_period (id),
    regular_minutes   INTEGER NOT NULL,
    overtime_minutes  INTEGER NOT NULL,
    tips_cents        INTEGER NOT NULL,
    PRIMARY KEY (period_id, person_id, place_id, origin_period_id)
) STRICT;
CREATE INDEX payroll_line_origin ON payroll_line (origin_period_id);
