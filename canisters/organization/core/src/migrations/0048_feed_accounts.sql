-- Bank feed accounts tied to a company (#195; security review #48). Each account
-- SimpleFIN or Plaid sees belongs to at most one company. Only that company's
-- accountants see it in the picker or link it; an account no one has assigned
-- yet shows only to the owner and admins, who assign it.
--
-- SimpleFIN accounts are also kept here as the picker's cached list (name,
-- institution, balance), so picking doesn't spend SimpleFIN's daily requests.
CREATE TABLE feed_account (
    provider            TEXT    NOT NULL CHECK (provider IN ('simplefin', 'plaid')),
    provider_account_id TEXT    NOT NULL,
    name                TEXT    NOT NULL DEFAULT '',
    institution         TEXT    NOT NULL DEFAULT '',
    currency            TEXT    NOT NULL DEFAULT '',
    balance_cents       INTEGER,
    seen_at_ns          INTEGER NOT NULL,
    legal_entity_id     INTEGER REFERENCES node (id),
    assigned_by         TEXT,
    assigned_at_ns      INTEGER,
    PRIMARY KEY (provider, provider_account_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX feed_account_entity ON feed_account (legal_entity_id);

-- SimpleFIN requests made per UTC day (Bridge asks for 24 or fewer). Checked and
-- counted before every call to SimpleFIN.
CREATE TABLE simplefin_budget (
    day  INTEGER PRIMARY KEY,
    used INTEGER NOT NULL CHECK (used >= 0)
) STRICT;

-- Accounts already linked belong to their bank account's company.
INSERT INTO feed_account (provider, provider_account_id, name, seen_at_ns,
                          legal_entity_id, assigned_by, assigned_at_ns)
SELECT f.provider, f.provider_account_id, f.provider_name, f.linked_at_ns,
       b.legal_entity_id, f.linked_by, f.linked_at_ns
FROM bank_feed f JOIN bank_account b ON b.id = f.bank_account_id;
