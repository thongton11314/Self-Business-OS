-- Regions and districts (#315): grouping nodes for oversight and reports. They
-- sit under the organization (a district may sit under a region), hold no money
-- and belong to no company. Locations keep their place under their company and
-- join one group through group_member.
--
-- SQLite can't change a CHECK in place, so `node` is rebuilt (the documented
-- 12-step way). The runner turns foreign keys off around this migration and
-- runs `PRAGMA foreign_key_check` before it commits.
CREATE TABLE node_new (
    id              INTEGER PRIMARY KEY,
    parent_id       INTEGER REFERENCES node (id),
    kind            TEXT    NOT NULL CHECK (kind IN
                        ('organization', 'legal_entity', 'holding_office', 'head_office', 'location',
                         'region', 'district')),
    name            TEXT    NOT NULL,
    legal_entity_id INTEGER REFERENCES node (id),
    time_zone       TEXT    NOT NULL,
    status          TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at_ns   INTEGER NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    address         TEXT,
    CHECK ((kind = 'organization') = (parent_id IS NULL)),
    CHECK (kind NOT IN ('region', 'district') OR legal_entity_id IS NULL)
) STRICT;
INSERT INTO node_new (id, parent_id, kind, name, legal_entity_id, time_zone, status,
                      created_at_ns, updated_at_ns, address)
    SELECT id, parent_id, kind, name, legal_entity_id, time_zone, status,
           created_at_ns, updated_at_ns, address FROM node;
DROP TABLE node;
ALTER TABLE node_new RENAME TO node;
CREATE INDEX node_parent ON node (parent_id);
CREATE INDEX node_legal_entity ON node (legal_entity_id);
CREATE UNIQUE INDEX node_one_organization ON node (kind) WHERE kind = 'organization';

-- Each location belongs to at most one region or district: its nearest group.
CREATE TABLE group_member (
    unit_id       INTEGER PRIMARY KEY REFERENCES node (id),
    group_id      INTEGER NOT NULL REFERENCES node (id),
    added_by      TEXT    NOT NULL,
    added_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX group_member_group ON group_member (group_id);
