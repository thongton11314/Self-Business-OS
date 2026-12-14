-- Authenticator codes for high-risk actions (#288; decision 0003 #4).
-- One authenticator per signed-in person. The secret is never returned.
CREATE TABLE mfa_secret (
    principal          TEXT    PRIMARY KEY,
    secret             BLOB    NOT NULL,
    -- Last 30-second step accepted, so a code is never used twice.
    last_step          INTEGER NOT NULL,
    failures           INTEGER NOT NULL DEFAULT 0,
    failure_window_ns  INTEGER NOT NULL DEFAULT 0,
    locked_until_ns    INTEGER NOT NULL DEFAULT 0,
    -- A confirmed code covers high-risk actions until then.
    step_up_until_ns   INTEGER NOT NULL DEFAULT 0,
    created_at_ns      INTEGER NOT NULL
) STRICT;

-- Which built-in roles require codes. The latest uncancelled row in effect
-- wins; turning a requirement off takes effect 24 hours later.
CREATE TABLE mfa_role_setting (
    id                 INTEGER PRIMARY KEY,
    role               TEXT    NOT NULL,
    required           INTEGER NOT NULL CHECK (required IN (0, 1)),
    effective_from_ns  INTEGER NOT NULL,
    created_by         TEXT    NOT NULL,
    created_at_ns      INTEGER NOT NULL,
    cancelled_at_ns    INTEGER,
    cancelled_by       TEXT
) STRICT;
CREATE INDEX mfa_role_setting_role ON mfa_role_setting (role, effective_from_ns);
