-- The owner being removed can object (decision 0094): alerts everyone, doesn't stop it.
ALTER TABLE owner_removal ADD COLUMN objected_at_ns INTEGER;
