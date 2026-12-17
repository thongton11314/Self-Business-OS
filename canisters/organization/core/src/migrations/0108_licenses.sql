-- Licenses for people and places, with expiry reminders (#587, decision
-- 0075, board 94). Only the last 4 characters of a license number are kept.

-- A kind of license a company tracks, such as "Nail technician (TDLR)" for a
-- person or "Salon license" for a place.
CREATE TABLE license_type (
    id             INTEGER PRIMARY KEY,
    company_id     INTEGER NOT NULL REFERENCES node (id),
    name           TEXT    NOT NULL,
    -- 1: held by a place, not a person.
    for_place      INTEGER NOT NULL DEFAULT 0 CHECK (for_place IN (0, 1)),
    archived       INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL,
    UNIQUE (company_id, name)
) STRICT;

-- A license type a job title (for people) or a place requires.
CREATE TABLE license_requirement (
    type_id        INTEGER NOT NULL REFERENCES license_type (id),
    job_title_id   INTEGER NOT NULL DEFAULT 0,
    place_id       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (type_id, job_title_id, place_id),
    CHECK ((job_title_id = 0) <> (place_id = 0))
) STRICT, WITHOUT ROWID;

CREATE TABLE license (
    id              INTEGER PRIMARY KEY,
    type_id         INTEGER NOT NULL REFERENCES license_type (id),
    -- Exactly one of person or place holds it.
    person_id       INTEGER REFERENCES person (id),
    place_id        INTEGER REFERENCES node (id),
    issuer          TEXT    NOT NULL,
    number_last4    TEXT    NOT NULL CHECK (length(number_last4) BETWEEN 1 AND 4),
    -- YYYY-MM-DD; none for a license that doesn't expire.
    expires_on      TEXT,
    -- The card's photo in the files canister.
    file_id         INTEGER,
    added_by        TEXT    NOT NULL,
    added_at_ns     INTEGER NOT NULL,
    -- HR or the owner checked it against the card.
    checked_by      TEXT,
    checked_at_ns   INTEGER,
    CHECK ((person_id IS NULL) <> (place_id IS NULL))
) STRICT;
CREATE INDEX license_person ON license (person_id, type_id);
CREATE INDEX license_place ON license (place_id, type_id);
CREATE INDEX license_expiry ON license (expires_on);

-- Each reminder milestone (60, 30, 7 days) is sent once per license.
CREATE TABLE license_reminder (
    license_id     INTEGER NOT NULL REFERENCES license (id),
    days           INTEGER NOT NULL,
    sent_at_ns     INTEGER NOT NULL,
    PRIMARY KEY (license_id, days)
) STRICT, WITHOUT ROWID;
