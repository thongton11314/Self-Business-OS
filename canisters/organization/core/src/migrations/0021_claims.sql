-- Expense claims with receipt photos (#83; design doc module 6, mockup boards 5
-- and 23). A person drafts a claim for money they spent for work, attaches the
-- receipt from the files canister and submits it; a reviewer at the location or
-- its company sends it back with a note, or approves it (#85). USD only.
CREATE TABLE claim (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    owner_principal TEXT    NOT NULL,
    company_id      INTEGER NOT NULL REFERENCES node (id),
    location_id     INTEGER NOT NULL REFERENCES node (id),
    spent_on        TEXT    NOT NULL,
    vendor          TEXT    NOT NULL,
    amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),
    -- An expense account of the company.
    account_id      INTEGER NOT NULL REFERENCES account (id),
    -- A client of the invoices module; kept loose so either side can ship first.
    client_id       INTEGER,
    note            TEXT,
    file_id         INTEGER REFERENCES file (id),
    status          TEXT    NOT NULL CHECK (status IN
                        ('draft', 'submitted', 'sent_back', 'approved', 'rejected', 'reimbursed')),
    submitted_at_ns INTEGER,
    decided_by      TEXT,
    decided_at_ns   INTEGER,
    decision_note   TEXT,
    created_at_ns   INTEGER NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX claim_owner ON claim (owner_principal, id);
CREATE INDEX claim_status ON claim (status, location_id);
CREATE INDEX claim_file ON claim (file_id);
