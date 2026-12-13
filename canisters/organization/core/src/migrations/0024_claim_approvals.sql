-- Claim approval within limits and reimbursement bills (#85; design doc
-- "Daily work" and "Suggested approval limits", decision 0016, mockup board 2).
-- Each reviewer's approval is kept; the claim is approved once someone whose
-- expense limit covers it approves, which creates and posts a bill payable to
-- the claimant (employee reimbursements payable, 2010).

-- The vendor that stands for a person being reimbursed (one per company).
ALTER TABLE vendor ADD COLUMN person_id INTEGER REFERENCES person (id);
CREATE UNIQUE INDEX vendor_person ON vendor (legal_entity_id, person_id)
    WHERE person_id IS NOT NULL;

ALTER TABLE claim ADD COLUMN bill_id INTEGER REFERENCES bill (id);

CREATE TABLE claim_approval (
    claim_id    INTEGER NOT NULL REFERENCES claim (id),
    approver    TEXT    NOT NULL,
    -- The approver's limit when they approved; NULL is no limit.
    limit_cents INTEGER,
    at_ns       INTEGER NOT NULL,
    PRIMARY KEY (claim_id, approver)
) STRICT;
