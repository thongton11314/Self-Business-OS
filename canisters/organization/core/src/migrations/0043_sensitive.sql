-- Salary, date of birth and home address, sealed in the browser with vetKeys
-- (#78; design doc "vetKeys key handling"; decisions 0002 #13, 0003 #12). The
-- canister keeps only ciphertext: one copy for HR at the company (sealed to
-- that company's HR key version) and one for the person.
CREATE TABLE person_sensitive (
    person_id       INTEGER NOT NULL REFERENCES person (id),
    company_id      INTEGER NOT NULL REFERENCES node (id),
    hr_version      INTEGER NOT NULL CHECK (hr_version >= 1),
    hr_ciphertext   BLOB    NOT NULL,
    self_ciphertext BLOB    NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    PRIMARY KEY (person_id, company_id)
) STRICT;
CREATE INDEX person_sensitive_company ON person_sensitive (company_id, hr_version);

-- The current HR key version per company; missing rows are version 1.
CREATE TABLE hr_key_version (
    company_id    INTEGER PRIMARY KEY REFERENCES node (id),
    version       INTEGER NOT NULL CHECK (version >= 1),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;
