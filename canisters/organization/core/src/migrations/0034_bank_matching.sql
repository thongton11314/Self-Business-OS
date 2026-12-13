-- Bank matching and rules (#89; design doc "Bank review", module 9). A bank
-- line is matched to bills, invoices, a day's card deposit or a journal already
-- in the books, or categorized to an account, by a person or by a rule. Each
-- part of a match is a row; a line split across several bills has several.

CREATE TABLE bank_rule (
    id              INTEGER PRIMARY KEY,
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    -- NULL: every bank account of the company.
    bank_account_id INTEGER REFERENCES bank_account (id),
    -- Lowercase text the line's description contains.
    contains        TEXT    NOT NULL,
    direction       TEXT    NOT NULL CHECK (direction IN ('in', 'out', 'any')),
    account_id      INTEGER NOT NULL REFERENCES account (id),
    -- NULL: the bank account's location on the line's date.
    unit_id         INTEGER REFERENCES node (id),
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    lines_matched   INTEGER NOT NULL DEFAULT 0,
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX bank_rule_entity ON bank_rule (legal_entity_id, archived);

CREATE TABLE bank_match (
    id              INTEGER PRIMARY KEY,
    bank_line_id    INTEGER NOT NULL REFERENCES bank_line (id),
    kind            TEXT    NOT NULL CHECK (kind IN
                        ('bill', 'invoice', 'sales_deposit', 'journal', 'category', 'cash_bag')),
    -- The bill, invoice or journal; the location for a sales deposit; the
    -- account for a category; the bag for a cash deposit (cash drawers, #92).
    ref_id          INTEGER NOT NULL,
    -- The business day of a sales deposit.
    ref_day         TEXT,
    amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),
    -- The journal this match posted (payments, deposits, categories).
    journal_id      INTEGER REFERENCES journal (id),
    rule_id         INTEGER REFERENCES bank_rule (id),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL
) STRICT;
CREATE INDEX bank_match_line ON bank_match (bank_line_id);
CREATE UNIQUE INDEX bank_match_deposit ON bank_match (ref_id, ref_day)
    WHERE kind = 'sales_deposit';
CREATE UNIQUE INDEX bank_match_journal ON bank_match (ref_id) WHERE kind = 'journal';
CREATE UNIQUE INDEX bank_match_cash_bag ON bank_match (ref_id) WHERE kind = 'cash_bag';
