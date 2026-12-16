-- Onboarding and offboarding items with owners, due dates, review and skip,
-- from a template per job title (#591, decision 0075, boards 90 and 91).

-- Who an item waits on: a role at the person's place (`location_manager`,
-- `hr_manager`, `owner`...) or `new_hire` for the person's own items. NULL on
-- items made before templates: the manager, as before.
ALTER TABLE hr_task ADD COLUMN owner_role TEXT;
-- Due this many days after the start date (onboarding) or the last day
-- (offboarding); negative is before. NULL: no due date. The date moves with
-- the start date or last day.
ALTER TABLE hr_task ADD COLUMN due_offset_days INTEGER;
-- 1: ticking it sends it to a reviewer; it counts as done once they approve.
ALTER TABLE hr_task ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0 CHECK (needs_review IN (0, 1));
ALTER TABLE hr_task ADD COLUMN submitted_by TEXT;
ALTER TABLE hr_task ADD COLUMN submitted_at_ns INTEGER;
-- Skipped with a reason: not needed for this person.
ALTER TABLE hr_task ADD COLUMN skip_reason TEXT;
-- What the app knows the item is, such as `final_pay` (shows the state's rule).
ALTER TABLE hr_task ADD COLUMN tag TEXT;

-- A checklist template: per company, per job title (job_title_id 0 is the
-- company's default) and kind. HR edits them; items already made stay.
CREATE TABLE hr_template (
    id             INTEGER PRIMARY KEY,
    company_id     INTEGER NOT NULL REFERENCES node (id),
    job_title_id   INTEGER NOT NULL,
    kind           TEXT    NOT NULL CHECK (kind IN ('onboarding', 'offboarding')),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL,
    UNIQUE (company_id, job_title_id, kind)
) STRICT;

CREATE TABLE hr_template_item (
    template_id     INTEGER NOT NULL REFERENCES hr_template (id),
    position        INTEGER NOT NULL,
    item            TEXT    NOT NULL,
    owner_role      TEXT    NOT NULL,
    due_offset_days INTEGER,
    needs_review    INTEGER NOT NULL CHECK (needs_review IN (0, 1)),
    tag             TEXT,
    PRIMARY KEY (template_id, position)
) STRICT, WITHOUT ROWID;

-- Why someone left, for the final pay rule: `resigned` or `let_go`. NULL on
-- last days recorded before this, and when not said.
ALTER TABLE offboarding ADD COLUMN leave_type TEXT CHECK (leave_type IN ('resigned', 'let_go'));
-- Set when someone ended access early with End access now.
ALTER TABLE offboarding ADD COLUMN ended_now_by TEXT;
ALTER TABLE offboarding ADD COLUMN ended_now_reason TEXT;
-- Shifts after the last day removed when it was recorded.
ALTER TABLE offboarding ADD COLUMN shifts_removed INTEGER NOT NULL DEFAULT 0;
