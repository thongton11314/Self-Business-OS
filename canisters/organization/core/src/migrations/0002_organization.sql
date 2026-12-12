-- Organization structure (design doc "Organization and ownership model").
-- One tree of nodes: the organization at the root, legal entities (companies and
-- holdings) under it, and financial units (holding office, head office, locations)
-- under their legal entity. `parent_id` is the oversight tree (regions and districts
-- slot in here in Release 2); `legal_entity_id` is the legal tree and never changes.
CREATE TABLE node (
    id              INTEGER PRIMARY KEY,
    parent_id       INTEGER REFERENCES node (id),
    kind            TEXT    NOT NULL CHECK (kind IN
                        ('organization', 'legal_entity', 'holding_office', 'head_office', 'location')),
    name            TEXT    NOT NULL,
    legal_entity_id INTEGER REFERENCES node (id),
    time_zone       TEXT    NOT NULL,
    status          TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at_ns   INTEGER NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    CHECK ((kind = 'organization') = (parent_id IS NULL))
) STRICT;
CREATE INDEX node_parent ON node (parent_id);
CREATE INDEX node_legal_entity ON node (legal_entity_id);
CREATE UNIQUE INDEX node_one_organization ON node (kind) WHERE kind = 'organization';

CREATE TABLE legal_entity (
    node_id                 INTEGER PRIMARY KEY REFERENCES node (id),
    entity_type             TEXT    NOT NULL CHECK (entity_type IN ('company', 'holding')),
    tax_id                  TEXT,
    currency                TEXT    NOT NULL DEFAULT 'USD',
    fiscal_year_start_month INTEGER NOT NULL DEFAULT 1 CHECK (fiscal_year_start_month BETWEEN 1 AND 12),
    basis                   TEXT    NOT NULL DEFAULT 'accrual' CHECK (basis IN ('accrual', 'cash'))
) STRICT;
