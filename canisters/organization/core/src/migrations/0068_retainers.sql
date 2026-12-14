-- Retainer invoices (#301): a monthly draft invoice for a retainer client,
-- prepared on a day of the month for review. Never sent by itself.
CREATE TABLE client_retainer (
    client_id     INTEGER PRIMARY KEY REFERENCES client (id),
    amount_cents  INTEGER NOT NULL CHECK (amount_cents > 0),
    description   TEXT    NOT NULL,
    day           INTEGER NOT NULL CHECK (day BETWEEN 1 AND 31),
    next_on       TEXT,
    status        TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'paused', 'stopped')),
    stopped_reason TEXT,
    created_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX client_retainer_due ON client_retainer (status, next_on);

-- One draft per client and month, so a retry never makes a second.
CREATE TABLE retainer_invoice (
    client_id  INTEGER NOT NULL REFERENCES client (id),
    month      TEXT    NOT NULL,
    invoice_id INTEGER NOT NULL REFERENCES invoice (id),
    PRIMARY KEY (client_id, month)
) STRICT;
