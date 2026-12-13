-- Business clients and their invoices, payments and credits (#86; design doc
-- module 7, decisions 0014 and 0016). Owned by `bos_core::invoices`. Amounts are
-- integer cents; quantities are thousandths (1.5 hours = 1500).
CREATE TABLE client (
    id                INTEGER PRIMARY KEY,
    legal_entity_id   INTEGER NOT NULL REFERENCES node (id),
    name              TEXT    NOT NULL,
    email             TEXT    NOT NULL DEFAULT '',
    billing_method    TEXT    NOT NULL CHECK (billing_method IN ('hourly', 'fixed', 'retainer', 'mix')),
    hourly_rate_cents INTEGER NOT NULL DEFAULT 0 CHECK (hourly_rate_cents >= 0),
    terms_days        INTEGER NOT NULL DEFAULT 30 CHECK (terms_days BETWEEN 0 AND 365),
    delivery          TEXT    NOT NULL DEFAULT 'both' CHECK (delivery IN ('pdf', 'link', 'both')),
    unit_id           INTEGER NOT NULL REFERENCES node (id),
    business_line_id  INTEGER,
    archived          INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by        TEXT    NOT NULL,
    updated_at_ns     INTEGER NOT NULL
) STRICT;
CREATE INDEX client_entity ON client (legal_entity_id);

CREATE TABLE invoice (
    id                  INTEGER PRIMARY KEY,
    legal_entity_id     INTEGER NOT NULL REFERENCES node (id),
    client_id           INTEGER NOT NULL REFERENCES client (id),
    unit_id             INTEGER NOT NULL REFERENCES node (id),
    number              INTEGER,                    -- given when sent
    status              TEXT    NOT NULL CHECK (status IN ('draft', 'sent', 'paid', 'void')),
    issue_date          TEXT,
    due_date            TEXT,
    memo                TEXT    NOT NULL DEFAULT '',
    total_cents         INTEGER NOT NULL DEFAULT 0,
    paid_cents          INTEGER NOT NULL DEFAULT 0,
    credited_cents      INTEGER NOT NULL DEFAULT 0,
    journal_id          INTEGER REFERENCES journal (id),
    link_sha256         BLOB    UNIQUE,              -- private link; only the hash is kept
    last_reminded_at_ns INTEGER,
    created_by          TEXT    NOT NULL,
    created_at_ns       INTEGER NOT NULL,
    UNIQUE (legal_entity_id, number)
) STRICT;
CREATE INDEX invoice_entity_status ON invoice (legal_entity_id, status);
CREATE INDEX invoice_client ON invoice (client_id);

CREATE TABLE invoice_line (
    id               INTEGER PRIMARY KEY,
    invoice_id       INTEGER NOT NULL REFERENCES invoice (id),
    description      TEXT    NOT NULL,
    quantity_milli   INTEGER NOT NULL CHECK (quantity_milli > 0),
    unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents >= 0),
    amount_cents     INTEGER NOT NULL,
    account_id       INTEGER NOT NULL REFERENCES account (id)
) STRICT;
CREATE INDEX invoice_line_invoice ON invoice_line (invoice_id);

CREATE TABLE invoice_payment (
    id                 INTEGER PRIMARY KEY,
    invoice_id         INTEGER NOT NULL REFERENCES invoice (id),
    paid_on            TEXT    NOT NULL,
    amount_cents       INTEGER NOT NULL CHECK (amount_cents > 0),
    deposit_account_id INTEGER NOT NULL REFERENCES account (id),
    journal_id         INTEGER NOT NULL REFERENCES journal (id),
    by_principal       TEXT    NOT NULL,
    at_ns              INTEGER NOT NULL
) STRICT;
CREATE INDEX invoice_payment_invoice ON invoice_payment (invoice_id);

-- Credits and write-offs. Over the accountant's limit they wait for the owner.
CREATE TABLE invoice_credit (
    id            INTEGER PRIMARY KEY,
    invoice_id    INTEGER NOT NULL REFERENCES invoice (id),
    amount_cents  INTEGER NOT NULL CHECK (amount_cents > 0),
    reason        TEXT    NOT NULL,
    status        TEXT    NOT NULL CHECK (status IN ('waiting_owner', 'applied', 'declined')),
    requested_by  TEXT    NOT NULL,
    decided_by    TEXT,
    journal_id    INTEGER REFERENCES journal (id),
    at_ns         INTEGER NOT NULL
) STRICT;
CREATE INDEX invoice_credit_invoice ON invoice_credit (invoice_id);
