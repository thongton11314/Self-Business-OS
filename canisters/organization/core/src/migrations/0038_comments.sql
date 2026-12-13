-- Comments with @mentions on any record (#72; design doc module 14, decision
-- 0002 #16). `record` names the record, like `bill:12`; `node_id` is where it
-- belongs when the comment was written. The audit trail notes each comment
-- but never its text.
CREATE TABLE comment (
    id            INTEGER PRIMARY KEY,
    record        TEXT    NOT NULL,
    node_id       INTEGER NOT NULL REFERENCES node (id),
    author        TEXT    NOT NULL,
    body          TEXT    NOT NULL CHECK (length(body) BETWEEN 1 AND 8000),
    created_at_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX comment_record ON comment (record, id);

-- Audit search by action and by record.
CREATE INDEX audit_event_action_at ON audit_event (action, at_ns);
CREATE INDEX audit_event_record ON audit_event (record);
