-- Earlier sealed copies of a person's private details (#276), so the payroll
-- dashboard can show a pay change in the period: old and new, opened in the
-- browser with the HR key. Ciphertext only, like person_sensitive. Copies
-- older than 120 days are dropped when HR saves again, and all of them when
-- the company's HR key is rotated.
CREATE TABLE person_sensitive_history (
    id              INTEGER PRIMARY KEY,
    person_id       INTEGER NOT NULL REFERENCES person (id),
    company_id      INTEGER NOT NULL REFERENCES node (id),
    hr_version      INTEGER NOT NULL CHECK (hr_version >= 1),
    hr_ciphertext   BLOB    NOT NULL,
    -- When this copy was first saved, and when a newer one replaced it.
    saved_at_ns     INTEGER NOT NULL,
    replaced_at_ns  INTEGER NOT NULL,
    replaced_by     TEXT    NOT NULL
) STRICT;
CREATE INDEX person_sensitive_history_person ON person_sensitive_history (company_id, person_id, replaced_at_ns);
