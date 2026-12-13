-- Payroll export (#260; decision 0031, mockup board 25 step 2). Each person's
-- employee ID at the company's payroll provider, so the exported file matches
-- the provider's people. Set by HR or the owner (`people.manage`).
CREATE TABLE payroll_provider_id (
    company_id   INTEGER NOT NULL REFERENCES node (id),
    person_id    INTEGER NOT NULL REFERENCES person (id),
    provider_id  TEXT    NOT NULL,
    updated_by   TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL,
    PRIMARY KEY (company_id, person_id)
) STRICT;
