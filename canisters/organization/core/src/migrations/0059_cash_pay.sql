-- Cash or split pay (#278; decision 0014, mockup board 21). How each person is
-- paid at a company: direct deposit, cash, or a split with a fixed cash amount.
-- Every dollar still runs through payroll; this records the method and the
-- person's signed receipt for the cash part. Changes wait 24 hours.
CREATE TABLE pay_method (
    company_id            INTEGER NOT NULL REFERENCES node (id),
    person_id             INTEGER NOT NULL REFERENCES person (id),
    method                TEXT    NOT NULL CHECK (method IN ('deposit', 'cash', 'split')),
    cash_cents            INTEGER NOT NULL DEFAULT 0 CHECK (cash_cents >= 0),
    pending_method        TEXT    CHECK (pending_method IN ('deposit', 'cash', 'split')),
    pending_cash_cents    INTEGER,
    pending_effective_ns  INTEGER,
    pending_by            TEXT,
    updated_by            TEXT    NOT NULL,
    updated_at_ns         INTEGER NOT NULL,
    PRIMARY KEY (company_id, person_id)
) STRICT;

-- The cash part of a posted payroll, signed for by the person.
CREATE TABLE cash_pay_receipt (
    id             INTEGER PRIMARY KEY,
    import_id      INTEGER NOT NULL REFERENCES payroll_import (id),
    company_id     INTEGER NOT NULL REFERENCES node (id),
    person_id      INTEGER NOT NULL REFERENCES person (id),
    location_id    INTEGER REFERENCES node (id),
    amount_cents   INTEGER NOT NULL CHECK (amount_cents > 0),
    status         TEXT    NOT NULL CHECK (status IN ('pending', 'signed', 'void')),
    signed_at_ns   INTEGER,
    signed_by      TEXT,
    -- 'person' when signed in the app, 'paper' when the owner recorded a paper signature.
    signed_how     TEXT    CHECK (signed_how IN ('person', 'paper')),
    void_reason    TEXT,
    created_at_ns  INTEGER NOT NULL
) STRICT;
CREATE INDEX cash_pay_receipt_import ON cash_pay_receipt (import_id);
CREATE INDEX cash_pay_receipt_person ON cash_pay_receipt (person_id, status);
