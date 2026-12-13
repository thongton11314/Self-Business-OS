-- Files kept in the organization's files canister (#79; decision 0017 #2, design
-- doc module 14). The books canister keeps who uploaded what, where, and its
-- SHA-256; the bytes live in the files canister. Uploads and downloads need a
-- short-lived, single-use ticket issued here; the files canister redeems it.
CREATE TABLE file (
    id              INTEGER PRIMARY KEY,
    owner_principal TEXT    NOT NULL,
    node_id         INTEGER NOT NULL REFERENCES node (id),
    kind            TEXT    NOT NULL CHECK (kind IN ('receipt', 'document')),
    name            TEXT    NOT NULL,
    mime            TEXT    NOT NULL,
    size            INTEGER NOT NULL CHECK (size > 0),
    sha256          BLOB    NOT NULL CHECK (length(sha256) = 32),
    status          TEXT    NOT NULL CHECK (status IN ('pending', 'stored')),
    created_at_ns   INTEGER NOT NULL,
    stored_at_ns    INTEGER
) STRICT;
CREATE INDEX file_owner_hash ON file (owner_principal, sha256);

-- Only the ticket's SHA-256 is kept, so a database copy can't be replayed.
CREATE TABLE file_ticket (
    hash            BLOB    PRIMARY KEY,
    file_id         INTEGER NOT NULL REFERENCES file (id),
    principal       TEXT    NOT NULL,
    purpose         TEXT    NOT NULL CHECK (purpose IN ('upload', 'download')),
    created_at_ns   INTEGER NOT NULL,
    expires_at_ns   INTEGER NOT NULL,
    used_at_ns      INTEGER
) STRICT;
CREATE INDEX file_ticket_principal ON file_ticket (principal, created_at_ns);
