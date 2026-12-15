-- Automatic clock-out (#460, mockup board 58): a shift still open at the
-- place's limit (default 12 hours) is clocked out at the limit and flagged until
-- someone fixes it; the person gets a "Still working?" reminder 2 hours before.
ALTER TABLE time_entry ADD COLUMN auto_closed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE time_entry ADD COLUMN nudged_at_ns INTEGER;
