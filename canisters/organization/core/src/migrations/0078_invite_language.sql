-- The language of an invitation email (#274; epic #13). Chosen on the invite
-- form; English unless the inviter picks Vietnamese.
ALTER TABLE staff_invite ADD COLUMN language TEXT NOT NULL DEFAULT 'en' CHECK (language IN ('en', 'vi'));
