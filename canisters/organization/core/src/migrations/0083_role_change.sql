-- One role per person (#407, decision 0048). A role change gives the new
-- role and ends the old grant when the new one starts. The new grant keeps
-- which grant it replaced and that grant's old end, so cancelling a change
-- that hasn't started yet puts the old role back as it was.
ALTER TABLE access_grant ADD COLUMN replaces_grant_id INTEGER REFERENCES access_grant(id);
ALTER TABLE access_grant ADD COLUMN replaced_valid_to_ns INTEGER;
