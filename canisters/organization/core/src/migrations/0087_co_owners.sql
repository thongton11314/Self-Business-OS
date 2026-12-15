-- Several owners per organization (decision 0050). The handover gains a third
-- choice, 'owner': the current owner stays on as Owner and the new person
-- becomes a co-owner after a 24-hour wait. Nothing references this table, so
-- it is rebuilt to widen the keep_as check.
CREATE TABLE ownership_handover_new (
    id              INTEGER PRIMARY KEY,
    from_principal  TEXT    NOT NULL,
    to_principal    TEXT    NOT NULL,
    -- What the old owner keeps afterwards: Admin, nothing, or Owner (co-owner).
    keep_as         TEXT    NOT NULL CHECK (keep_as IN ('admin', 'leave', 'owner')),
    status          TEXT    NOT NULL CHECK (status IN
                        ('offered', 'accepted', 'done', 'cancelled', 'declined', 'expired')),
    started_at_ns   INTEGER NOT NULL,
    offer_ends_ns   INTEGER NOT NULL,
    accepted_at_ns  INTEGER,
    effective_at_ns INTEGER,
    closed_at_ns    INTEGER,
    closed_by       TEXT,
    CHECK (from_principal <> to_principal)
);
INSERT INTO ownership_handover_new SELECT * FROM ownership_handover;
DROP TABLE ownership_handover;
ALTER TABLE ownership_handover_new RENAME TO ownership_handover;
CREATE UNIQUE INDEX ownership_handover_open ON ownership_handover ((1))
    WHERE status IN ('offered', 'accepted');

-- Removing an owner, or an owner stepping down (decision 0050). Any owner
-- starts it with an authenticator code; it takes effect after 24 hours unless
-- another owner (or whoever started it) cancels. The owner being removed by
-- someone else can't cancel. The last owner is never removed.
CREATE TABLE owner_removal (
    id               INTEGER PRIMARY KEY,
    target_principal TEXT    NOT NULL,
    by_principal     TEXT    NOT NULL,
    -- What the removed owner keeps: Admin, or nothing.
    then_role        TEXT    NOT NULL CHECK (then_role IN ('admin', 'leave')),
    status           TEXT    NOT NULL CHECK (status IN ('waiting', 'done', 'cancelled')),
    started_at_ns    INTEGER NOT NULL,
    effective_at_ns  INTEGER NOT NULL,
    closed_at_ns     INTEGER,
    closed_by        TEXT
) STRICT;

-- One waiting removal per owner.
CREATE UNIQUE INDEX owner_removal_open ON owner_removal (target_principal)
    WHERE status = 'waiting';
