-- A work email someone else changed isn't used for the weekly digest until the
-- person saves their profile on Me (#203); the old address is told.
ALTER TABLE person ADD COLUMN work_email_confirmed INTEGER NOT NULL DEFAULT 1
    CHECK (work_email_confirmed IN (0, 1));
