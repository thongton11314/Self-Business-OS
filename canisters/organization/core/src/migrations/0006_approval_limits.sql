-- Approval limits per company, role and kind of item (#75; design doc "Suggested
-- approval limits"). A missing row means the default in code (bos_core::limits);
-- a row with limit_cents NULL means no limit.
CREATE TABLE approval_limit (
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    kind            TEXT    NOT NULL CHECK (kind IN ('journal', 'expense')),
    role            TEXT    NOT NULL,
    limit_cents     INTEGER CHECK (limit_cents IS NULL OR limit_cents >= 0),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    PRIMARY KEY (legal_entity_id, kind, role)
) STRICT;
