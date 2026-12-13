-- Tasks inbox (#104; design doc module 13, mockup board 2). Approvals are worked
-- out live from the approval queues; this table holds reminders people set for
-- themselves and mentions others add.
CREATE TABLE task (
    id             INTEGER PRIMARY KEY,
    -- Principal the task is for.
    assignee       TEXT    NOT NULL,
    kind           TEXT    NOT NULL CHECK (kind IN ('reminder', 'mention')),
    title          TEXT    NOT NULL,
    -- Local date YYYY-MM-DD, or NULL for no due date.
    due_date       TEXT,
    -- Record it points at, such as bill:12.
    record         TEXT,
    node_id        INTEGER REFERENCES node (id),
    created_by     TEXT    NOT NULL,
    created_at_ns  INTEGER NOT NULL,
    done_at_ns     INTEGER
) STRICT;
CREATE INDEX task_open ON task (assignee, done_at_ns);

-- Late approvals already emailed, so each approver hears about each item once.
CREATE TABLE task_nudge (
    assignee    TEXT    NOT NULL,
    item        TEXT    NOT NULL,
    sent_at_ns  INTEGER NOT NULL,
    PRIMARY KEY (assignee, item)
) STRICT, WITHOUT ROWID;
