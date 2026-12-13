-- A second person on the bank inbox (#211, decision 0028 #1).
-- Accounts a bank account may map to: bank and card accounts only.
ALTER TABLE account ADD COLUMN bank INTEGER NOT NULL DEFAULT 0 CHECK (bank IN (0, 1));
UPDATE account SET bank = 1
 WHERE code IN ('1000', '1010', '2100')
    OR id IN (SELECT ledger_account_id FROM bank_account);
-- A rule files lines from an imported file only once someone other than its
-- last editor approved it.
ALTER TABLE bank_rule ADD COLUMN changed_by TEXT;
UPDATE bank_rule SET changed_by = created_by;
ALTER TABLE bank_rule ADD COLUMN approved_by TEXT;
-- A changed ledger mapping waits 24 hours and can be cancelled.
ALTER TABLE bank_account ADD COLUMN pending_ledger_account_id INTEGER REFERENCES account (id);
ALTER TABLE bank_account ADD COLUMN pending_from_ns INTEGER;
ALTER TABLE bank_account ADD COLUMN pending_by TEXT;
