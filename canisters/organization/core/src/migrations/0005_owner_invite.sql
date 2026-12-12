-- One-time owner invites (#69). A controller creates one while the organization
-- has no owner; the owner's first sign-in redeems it and becomes the owner.
-- Only the SHA-256 of the code is stored, so a copy of the database can't be used
-- to claim the organization.
CREATE TABLE owner_invite (
    id               INTEGER PRIMARY KEY,
    code_sha256      BLOB    NOT NULL UNIQUE CHECK (length(code_sha256) = 32),
    created_by       TEXT    NOT NULL,
    created_at_ns    INTEGER NOT NULL,
    expires_at_ns    INTEGER NOT NULL,
    used_at_ns       INTEGER,
    used_by          TEXT,
    cancelled_at_ns  INTEGER,
    CHECK (used_at_ns IS NULL OR cancelled_at_ns IS NULL)
) STRICT;
