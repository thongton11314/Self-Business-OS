-- Admins above owners for access (decision 0051): an Admin removes another
-- Admin after 24 hours, like an owner removal, so the same table holds both.
ALTER TABLE owner_removal ADD COLUMN role TEXT NOT NULL DEFAULT 'owner'
    CHECK (role IN ('owner', 'admin'));
