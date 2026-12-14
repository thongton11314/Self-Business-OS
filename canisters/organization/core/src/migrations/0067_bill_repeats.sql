-- Repeating bills (#299): a schedule that enters the same bill on each date
-- and sends it for approval. It never posts on its own (decision 0016).
CREATE TABLE bill_repeat (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node(id),
    vendor_id       INTEGER NOT NULL REFERENCES vendor(id),
    unit_id         INTEGER NOT NULL REFERENCES node(id),
    memo            TEXT,
    every           TEXT    NOT NULL CHECK (every IN ('week', 'month', 'quarter', 'year')),
    start_on        TEXT    NOT NULL,
    -- Ends on this date, after this many bills, or never.
    end_on          TEXT,
    end_after       INTEGER CHECK (end_after IS NULL OR end_after > 0),
    made            INTEGER NOT NULL DEFAULT 0,
    next_on         TEXT,
    status          TEXT    NOT NULL DEFAULT 'active'
                            CHECK (status IN ('active', 'paused', 'stopped', 'ended')),
    paused_reason   TEXT,
    last_bill_id    INTEGER REFERENCES bill(id),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    CHECK (end_on IS NULL OR end_after IS NULL)
);
CREATE INDEX bill_repeat_due ON bill_repeat (status, next_on);

CREATE TABLE bill_repeat_line (
    repeat_id    INTEGER NOT NULL REFERENCES bill_repeat(id),
    account_id   INTEGER NOT NULL REFERENCES account(id),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    memo         TEXT
);
CREATE INDEX bill_repeat_line_repeat ON bill_repeat_line (repeat_id);
