-- Append-only audit trail (decision 0002 #16; design doc "Core data model").
-- Before and after values are SHA-256 digests, never personal data (review S15).
CREATE TABLE audit_event (
    id            INTEGER PRIMARY KEY,
    at_ns         INTEGER NOT NULL,
    actor         TEXT    NOT NULL,
    node_id       INTEGER,
    action        TEXT    NOT NULL,
    record        TEXT,
    before_digest BLOB,
    after_digest  BLOB,
    outcome       TEXT    NOT NULL CHECK (outcome IN ('ok', 'denied'))
) STRICT;
CREATE INDEX audit_event_at ON audit_event (at_ns);
CREATE INDEX audit_event_node_at ON audit_event (node_id, at_ns);
CREATE INDEX audit_event_actor_at ON audit_event (actor, at_ns);

CREATE TRIGGER audit_event_no_update BEFORE UPDATE ON audit_event
BEGIN SELECT RAISE(ABORT, 'audit trail is append-only'); END;
CREATE TRIGGER audit_event_no_delete BEFORE DELETE ON audit_event
BEGIN SELECT RAISE(ABORT, 'audit trail is append-only'); END;
-- INSERT OR REPLACE would delete an old row without firing the DELETE trigger.
CREATE TRIGGER audit_event_no_replace BEFORE INSERT ON audit_event
WHEN NEW.id IS NOT NULL AND EXISTS (SELECT 1 FROM audit_event WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'audit trail is append-only'); END;
