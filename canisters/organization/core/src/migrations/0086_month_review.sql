-- Month in review (#392, decision 0044). When a month is signed off, Ask writes
-- a one-page plain-language review from that frozen version, once. Kept beside
-- the version; a month reopened and signed off again gets a new version and so
-- a new review.
CREATE TABLE month_review (
    id              INTEGER PRIMARY KEY,
    version_id      INTEGER NOT NULL UNIQUE REFERENCES report_version (id),
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    period          INTEGER NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('writing', 'written', 'failed')),
    body            TEXT,
    model           TEXT,
    started_by      TEXT    NOT NULL,
    started_at_ns   INTEGER NOT NULL,
    written_at_ns   INTEGER
) STRICT;
