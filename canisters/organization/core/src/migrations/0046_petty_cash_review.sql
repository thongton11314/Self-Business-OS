-- A petty cash count more than $10 off waits for someone else's review before
-- the difference posts, like a cash drawer close (#199). While it waits the
-- difference is in `pending_cents` and the entry changes nothing.
ALTER TABLE petty_cash_entry ADD COLUMN pending_cents INTEGER;
ALTER TABLE petty_cash_entry ADD COLUMN reviewed_by TEXT;
ALTER TABLE petty_cash_entry ADD COLUMN reviewed_at_ns INTEGER;
