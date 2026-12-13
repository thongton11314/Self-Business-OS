-- Weekly timesheets and approval (#82; design doc "Suggested approval limits",
-- mockup board 2). A person submits a week; each place they worked at gets a
-- sheet that its manager approves or sends back. Weeks run Monday to Sunday in
-- the place's time zone. Overtime is over 40 hours for the person's whole week;
-- more than 10 hours of overtime needs the owner. Approved time is locked until
-- the sheet is reopened, and invoices mark the time they bill (#86).
CREATE TABLE timesheet (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    place_id        INTEGER NOT NULL REFERENCES node (id),
    -- The Monday that starts the week, YYYY-MM-DD.
    week_start      TEXT    NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('submitted', 'approved', 'sent_back')),
    minutes         INTEGER NOT NULL,
    -- The person's overtime for the whole week (all places).
    overtime_minutes INTEGER NOT NULL,
    needs_owner     INTEGER NOT NULL CHECK (needs_owner IN (0, 1)),
    submitted_by    TEXT    NOT NULL,
    submitted_at_ns INTEGER NOT NULL,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    note            TEXT,
    UNIQUE (person_id, place_id, week_start)
) STRICT;
CREATE INDEX timesheet_place ON timesheet (place_id, status);

-- The invoice that billed an entry (#86); NULL until billed.
ALTER TABLE time_entry ADD COLUMN invoice_id INTEGER;
