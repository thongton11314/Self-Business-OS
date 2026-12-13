-- A new export key waits 24 hours before exports use it, and the owner is
-- emailed (#194; decision 0003 #9). The first key ever set starts at once.
ALTER TABLE export_key ADD COLUMN active_from_ns INTEGER NOT NULL DEFAULT 0;
