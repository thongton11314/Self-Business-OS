-- Team hours (#535, decision 0068): minutes after a published shift's start
-- that still count as on time, per place; empty follows the place above
-- (default 5).
ALTER TABLE clock_rule ADD COLUMN late_grace_min INTEGER CHECK (late_grace_min BETWEEN 0 AND 60);
