-- Vendors and bills with approval (#84; design doc module 8). An accountant
-- enters a bill (or a vendor credit note) with its receipt, lines by expense
-- account and the location it belongs to; someone else approves it within
-- their expense limit (maker-checker), which posts it: expenses at that
-- location against accounts payable. Payments, partial ones too, post cash
-- against payables.
CREATE TABLE vendor (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    name            TEXT    NOT NULL,
    email           TEXT,
    terms_days      INTEGER NOT NULL CHECK (terms_days BETWEEN 0 AND 365),
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at_ns   INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX vendor_name ON vendor (legal_entity_id, lower(name)) WHERE archived = 0;

CREATE TABLE bill (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    vendor_id       INTEGER NOT NULL REFERENCES vendor (id),
    kind            TEXT    NOT NULL CHECK (kind IN ('bill', 'credit')),
    vendor_ref      TEXT,
    bill_date       TEXT    NOT NULL,
    due_date        TEXT    NOT NULL,
    unit_id         INTEGER NOT NULL REFERENCES node (id),
    memo            TEXT,
    file_id         INTEGER REFERENCES file (id),
    -- An expense claim this bill pays back (#85).
    claim_id        INTEGER REFERENCES claim (id),
    total_cents     INTEGER NOT NULL CHECK (total_cents > 0),
    paid_cents      INTEGER NOT NULL DEFAULT 0,
    status          TEXT    NOT NULL CHECK (status IN
                        ('draft', 'submitted', 'posted', 'paid', 'void')),
    created_by      TEXT    NOT NULL,
    approved_by     TEXT,
    journal_id      INTEGER REFERENCES journal (id),
    created_at_ns   INTEGER NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX bill_entity ON bill (legal_entity_id, status, due_date);
CREATE INDEX bill_vendor_ref ON bill (vendor_id, vendor_ref);

CREATE TABLE bill_line (
    id              INTEGER PRIMARY KEY,
    bill_id         INTEGER NOT NULL REFERENCES bill (id),
    account_id      INTEGER NOT NULL REFERENCES account (id),
    amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),
    memo            TEXT
) STRICT;
CREATE INDEX bill_line_bill ON bill_line (bill_id);

CREATE TABLE bill_payment (
    id              INTEGER PRIMARY KEY,
    bill_id         INTEGER NOT NULL REFERENCES bill (id),
    paid_on         TEXT    NOT NULL,
    amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),
    account_id      INTEGER NOT NULL REFERENCES account (id),
    journal_id      INTEGER NOT NULL REFERENCES journal (id),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX bill_payment_bill ON bill_payment (bill_id);
