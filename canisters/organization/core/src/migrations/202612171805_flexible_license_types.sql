-- Flexible license types (#706, decision 0096, boards 138 to 140). Additions
-- only: existing types keep today's behaviour (reminders at 60, 30 and 7
-- days; held by a person or a place; every requirement needed).

-- A group to sort types under, such as "Professional" or "Place permits".
ALTER TABLE license_type ADD COLUMN grp TEXT NOT NULL DEFAULT '';
-- Filled in as the issuer when someone adds a license of this type.
ALTER TABLE license_type ADD COLUMN issuer TEXT NOT NULL DEFAULT '';
-- Shown on the schedule instead of the full name.
ALTER TABLE license_type ADD COLUMN short_name TEXT NOT NULL DEFAULT '';
-- 1: held by the business itself (for_place is 1 too; the holder is the company).
ALTER TABLE license_type ADD COLUMN for_business INTEGER NOT NULL DEFAULT 0 CHECK (for_business IN (0, 1));
-- 0: it never runs out; no expiry asked and no reminders.
ALTER TABLE license_type ADD COLUMN expires INTEGER NOT NULL DEFAULT 1 CHECK (expires IN (0, 1));
-- How long it is usually good for, to suggest the next expiry; 0 when unknown.
ALTER TABLE license_type ADD COLUMN valid_months INTEGER NOT NULL DEFAULT 0 CHECK (valid_months BETWEEN 0 AND 120);
-- Reminder milestones in days before expiry, comma separated, at most 4.
ALTER TABLE license_type ADD COLUMN remind_days TEXT NOT NULL DEFAULT '60,30,7';
-- Shown in each reminder, such as the classes needed before renewing.
ALTER TABLE license_type ADD COLUMN renew_note TEXT NOT NULL DEFAULT '';
-- Card photo: 0 not asked, 1 optional, 2 required.
ALTER TABLE license_type ADD COLUMN photo INTEGER NOT NULL DEFAULT 1 CHECK (photo IN (0, 1, 2));
ALTER TABLE license_type ADD COLUMN ask_issued_on INTEGER NOT NULL DEFAULT 0 CHECK (ask_issued_on IN (0, 1));
-- 1: made with "Something else" and not yet kept, renamed or folded by HR.
ALTER TABLE license_type ADD COLUMN review INTEGER NOT NULL DEFAULT 0 CHECK (review IN (0, 1));
-- Set when this type was merged into another; it is archived too.
ALTER TABLE license_type ADD COLUMN merged_into INTEGER REFERENCES license_type (id);

-- Requirements of one job title with the same non-zero any_of are one
-- "any one of" group: holding one of them is enough. 0: each is needed.
ALTER TABLE license_requirement ADD COLUMN any_of INTEGER NOT NULL DEFAULT 0;

-- YYYY-MM-DD, when the type asks for it.
ALTER TABLE license ADD COLUMN issued_on TEXT;
