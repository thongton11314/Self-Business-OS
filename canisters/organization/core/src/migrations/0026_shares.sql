-- Attachments on records and expiring share links (#80; decision 0003 #14,
-- design doc "Threats" #14). Owned by `bos_core::shares`. Files themselves are
-- in `file` (#79); these tables only point at them.

-- A file attached to a record (a journal or an invoice). Removing keeps the row.
CREATE TABLE attachment (
    id              INTEGER PRIMARY KEY,
    file_id         INTEGER NOT NULL REFERENCES file (id),
    record_kind     TEXT    NOT NULL CHECK (record_kind IN ('journal', 'invoice')),
    record_id       INTEGER NOT NULL,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    attached_by     TEXT    NOT NULL,
    attached_at_ns  INTEGER NOT NULL,
    removed_by      TEXT,
    removed_at_ns   INTEGER
) STRICT;
CREATE INDEX attachment_record ON attachment (record_kind, record_id);
CREATE UNIQUE INDEX attachment_once ON attachment (file_id, record_kind, record_id)
    WHERE removed_at_ns IS NULL;

-- A link that opens a set of a company's files for a few days. Only the
-- SHA-256 of the link's code is kept.
CREATE TABLE share_link (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    code_sha256     BLOB    NOT NULL UNIQUE CHECK (length(code_sha256) = 32),
    label           TEXT    NOT NULL,
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    expires_at_ns   INTEGER NOT NULL,
    revoked_by      TEXT,
    revoked_at_ns   INTEGER
) STRICT;
CREATE INDEX share_link_entity ON share_link (legal_entity_id, created_at_ns);

CREATE TABLE share_link_file (
    link_id INTEGER NOT NULL REFERENCES share_link (id),
    file_id INTEGER NOT NULL REFERENCES file (id),
    PRIMARY KEY (link_id, file_id)
) STRICT, WITHOUT ROWID;

-- Every download attempt through a link, allowed or not.
CREATE TABLE share_access (
    id         INTEGER PRIMARY KEY,
    link_id    INTEGER NOT NULL REFERENCES share_link (id),
    file_id    INTEGER,
    principal  TEXT    NOT NULL,
    outcome    TEXT    NOT NULL CHECK (outcome IN ('downloaded', 'expired', 'revoked', 'not_in_link')),
    at_ns      INTEGER NOT NULL
) STRICT;
CREATE INDEX share_access_link ON share_access (link_id, at_ns);
