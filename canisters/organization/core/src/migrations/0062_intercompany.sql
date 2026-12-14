-- Intercompany entries (#297): one entry in each company, posted, rejected and
-- reversed together. Each journal names the other one.
ALTER TABLE journal ADD COLUMN partner_journal_id INTEGER REFERENCES journal (id);
CREATE INDEX journal_partner ON journal (partner_journal_id)
    WHERE partner_journal_id IS NOT NULL;

-- New template accounts for every company that doesn't have the code yet:
-- 1095 Transfers in transit (#296, counts as cash), 1400 Due from and 2450 Due
-- to related companies (outside the 1500 fixed-asset and 2500 loan ranges, so
-- cash flow sections and ROI are unchanged). A company that already uses one
-- of these codes keeps its own account.
INSERT OR IGNORE INTO account (legal_entity_id, code, name, account_type, created_at_ns)
SELECT n.id, c.code, c.name, c.account_type, 0
FROM node n,
     (SELECT '1095' AS code, 'Transfers in transit' AS name, 'asset' AS account_type
      UNION ALL SELECT '1400', 'Due from related companies', 'asset'
      UNION ALL SELECT '2450', 'Due to related companies', 'liability') c
WHERE n.kind = 'legal_entity';
