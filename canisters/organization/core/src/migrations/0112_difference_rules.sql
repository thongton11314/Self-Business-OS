-- "Do this next time" for a close match's difference (#639): a rule that only
-- prefills where a fee or difference goes; it never files a line by itself.
ALTER TABLE bank_rule ADD COLUMN for_difference INTEGER NOT NULL DEFAULT 0
    CHECK (for_difference IN (0, 1));
