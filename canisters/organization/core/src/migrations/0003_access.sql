-- Grants: who, which role, which node, operate or oversee (design doc "Access model").
-- Roles and their capabilities are defined in code (bos_core::access); custom roles
-- arrive in Release 2 with their own table.
CREATE TABLE access_grant (
    id             INTEGER PRIMARY KEY,
    principal      TEXT    NOT NULL,
    role           TEXT    NOT NULL,
    node_id        INTEGER NOT NULL REFERENCES node (id),
    mode           TEXT    NOT NULL CHECK (mode IN ('operate', 'oversee')),
    valid_from_ns  INTEGER NOT NULL,
    valid_to_ns    INTEGER,
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL,
    revoked_at_ns  INTEGER,
    revoked_by     TEXT
) STRICT;
CREATE INDEX access_grant_principal ON access_grant (principal);
CREATE INDEX access_grant_node ON access_grant (node_id);
