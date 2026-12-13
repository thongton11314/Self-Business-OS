-- Admin operations (#73; design doc "Admin portal" and "Incident response";
-- decisions 0002 #5 to #7, 0003 #8 and #22).

-- The owner's read-only switch. One row.
CREATE TABLE ops_freeze (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    frozen       INTEGER NOT NULL CHECK (frozen IN (0, 1)),
    reason       TEXT,
    by_principal TEXT    NOT NULL,
    at_ns        INTEGER NOT NULL
) STRICT;

-- Years each kind of record is kept; missing rows use the default. The floor
-- is enforced in code (financial and payroll: 7 years).
CREATE TABLE retention (
    record_type   TEXT    PRIMARY KEY,
    years         INTEGER NOT NULL CHECK (years BETWEEN 1 AND 50),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;

-- Session length per role, in hours; missing rows use the default.
CREATE TABLE session_length (
    role          TEXT    PRIMARY KEY,
    hours         INTEGER NOT NULL CHECK (hours BETWEEN 1 AND 24),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;

-- One cycles balance a day, for the burn rate. Kept 60 days.
CREATE TABLE cycles_sample (
    day    INTEGER PRIMARY KEY,
    at_ns  INTEGER NOT NULL,
    cycles INTEGER NOT NULL
) STRICT;

-- The owner's age public key that database exports are encrypted to.
CREATE TABLE export_key (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    recipient    TEXT    NOT NULL,
    by_principal TEXT    NOT NULL,
    at_ns        INTEGER NOT NULL
) STRICT;

-- Each encrypted export. The payload key is dropped when the download ends or
-- the run expires; the header is safe to keep (it only opens with the owner's
-- private key).
CREATE TABLE export_run (
    id             INTEGER PRIMARY KEY,
    by_principal   TEXT    NOT NULL,
    started_at_ns  INTEGER NOT NULL,
    plain_bytes    INTEGER NOT NULL,
    header         BLOB    NOT NULL,
    payload_key    BLOB,
    finished_at_ns INTEGER
) STRICT;
