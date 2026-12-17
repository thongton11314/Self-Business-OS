-- The bank inbox's "Done by itself" tab (#638) lists lines the system filed,
-- newest first: find them without scanning every match.
CREATE INDEX bank_match_created_by ON bank_match (created_by, created_at_ns);
