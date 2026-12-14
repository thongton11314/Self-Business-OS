-- Suggested bank rules (#303): suggestions someone dismissed don't come back.
CREATE TABLE bank_rule_dismissal (
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    contains        TEXT    NOT NULL,
    direction       TEXT    NOT NULL CHECK (direction IN ('in', 'out', 'any')),
    account_id      INTEGER NOT NULL REFERENCES account (id),
    unit_id         INTEGER NOT NULL REFERENCES node (id),
    dismissed_by    TEXT    NOT NULL,
    dismissed_at_ns INTEGER NOT NULL,
    PRIMARY KEY (legal_entity_id, contains, direction, account_id, unit_id)
) STRICT;
