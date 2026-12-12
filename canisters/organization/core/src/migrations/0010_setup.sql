-- Guided setup and business setup (#74; design doc "Guided setup", decision 0013).
-- A location's street address, typed by hand for now; map search fills it later.
ALTER TABLE node ADD COLUMN address TEXT;

-- Guided setup steps the owner skipped or marked done. Most steps finish on their
-- own from the data (a company exists, a location exists...); a row here records
-- a choice the data can't show. No row means "not started".
CREATE TABLE setup_step (
    step          TEXT    PRIMARY KEY,
    status        TEXT    NOT NULL CHECK (status IN ('skipped', 'done')),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;
