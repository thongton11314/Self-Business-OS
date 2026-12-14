-- What-if scenarios (#314; decisions 0013 and 0035, mockup board 34). Levers
-- on top of the current pace, saved per company or for the whole
-- organization. Scenarios never change the books; one can start a draft
-- budget, which stays if the scenario is deleted.
CREATE TABLE scenario (
    id            INTEGER PRIMARY KEY,
    scope_id      INTEGER NOT NULL REFERENCES node (id),
    name          TEXT    NOT NULL,
    levers_json   TEXT    NOT NULL,
    created_by    TEXT    NOT NULL,
    created_at_ns INTEGER NOT NULL,
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX scenario_scope ON scenario (scope_id);
