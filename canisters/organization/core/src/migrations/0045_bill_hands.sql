-- Everyone who entered, changed or submitted a bill (#190, security review #48).
-- None of them may approve it, so four-eyes can't be skipped by editing a
-- colleague's draft and then approving it. Owned by `bos_core::bills`.
CREATE TABLE bill_hand (
    bill_id    INTEGER NOT NULL REFERENCES bill (id),
    principal  TEXT    NOT NULL,
    PRIMARY KEY (bill_id, principal)
) STRICT, WITHOUT ROWID;

INSERT OR IGNORE INTO bill_hand (bill_id, principal) SELECT id, created_by FROM bill;
