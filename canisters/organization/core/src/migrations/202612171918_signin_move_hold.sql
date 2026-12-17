-- Move sign-in checks the new sign-in's verified email (#723, decision 0099).
-- A sign-in whose provider email doesn't match the person's is held here until
-- the starter, an owner or a Global Admin lets it in.
ALTER TABLE signin_move ADD COLUMN held_by TEXT;
ALTER TABLE signin_move ADD COLUMN held_at_ns INTEGER;
