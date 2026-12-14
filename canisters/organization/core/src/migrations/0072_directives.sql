-- Directives and correction requests (#316): an overseer asks someone under
-- them to do something, or to fix a linked record, by a date. Late ones go to
-- the person's manager in the tree after 3 days and to the owner after 7.
CREATE TABLE directive (
    id             INTEGER PRIMARY KEY,
    kind           TEXT    NOT NULL CHECK (kind IN ('directive', 'correction')),
    sender         TEXT    NOT NULL,
    recipient      TEXT    NOT NULL,
    -- The place the recipient works at, where the directive applies.
    node_id        INTEGER NOT NULL REFERENCES node (id),
    -- A linked record such as expense_claim:12; required for a correction.
    record         TEXT,
    -- Free text: kept with the record (data map: free text).
    text           TEXT    NOT NULL,
    -- Local date YYYY-MM-DD.
    due_date       TEXT    NOT NULL,
    status         TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'answered', 'closed')),
    answer         TEXT    NOT NULL DEFAULT '',
    answered_at_ns INTEGER,
    closed_at_ns   INTEGER,
    closed_by      TEXT,
    -- 0 none, 1 sent to the manager, 2 sent to the owner.
    escalation     INTEGER NOT NULL DEFAULT 0 CHECK (escalation BETWEEN 0 AND 2),
    escalated_to   TEXT,
    created_at_ns  INTEGER NOT NULL
) STRICT;
CREATE INDEX directive_recipient ON directive (recipient, status);
CREATE INDEX directive_sender ON directive (sender, status);
CREATE INDEX directive_open ON directive (status, due_date);
