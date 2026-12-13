-- Admin-adjustable roles with protected defaults (#242, decision 0030).
-- The defaults stay in code (bos_core::access::Role::caps). These tables hold only
-- what an admin or the owner changed, so an empty table means today's matrix.

-- Roles copied from a built-in role. A grant of one stores the built-in role in
-- access_grant.role (which decides modes, places and who may give it) and the
-- custom role here; its permissions start as the built-in role's defaults.
CREATE TABLE custom_role (
    id             INTEGER PRIMARY KEY,
    name           TEXT    NOT NULL,
    base_role      TEXT    NOT NULL,
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL,
    deleted_at_ns  INTEGER,
    deleted_by     TEXT
) STRICT;

ALTER TABLE access_grant ADD COLUMN custom_role_id INTEGER REFERENCES custom_role (id);

-- Each change to one permission of one role. The latest change in force wins;
-- a change of an owner-only permission that widens access waits 24 hours and can
-- be cancelled until then. Rows are never deleted, so this is also the history.
CREATE TABLE role_change (
    id                 INTEGER PRIMARY KEY,
    role_key           TEXT    NOT NULL,
    cap_key            TEXT    NOT NULL,
    allowed            INTEGER NOT NULL CHECK (allowed IN (0, 1)),
    effective_from_ns  INTEGER NOT NULL,
    created_by         TEXT    NOT NULL,
    created_at_ns      INTEGER NOT NULL,
    cancelled_at_ns    INTEGER,
    cancelled_by       TEXT
) STRICT;
CREATE INDEX role_change_role ON role_change (role_key, effective_from_ns);
