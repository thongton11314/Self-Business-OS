-- Transfers between bank accounts (#296): two bank lines, money out of one
-- account and the same amount into another within 5 days. Each line is filed
-- (bank_match kind 'category') against the account on the other side of the
-- journal that moved it: the other bank account, or Due from or Due to. This table
-- ties the two lines so undoing either undoes both. Within one company both
-- lines share one journal; between companies each line has its company's half
-- of an intercompany pair (#297).
CREATE TABLE bank_transfer (
    id              INTEGER PRIMARY KEY,
    out_line_id     INTEGER NOT NULL UNIQUE REFERENCES bank_line (id),
    in_line_id      INTEGER NOT NULL UNIQUE REFERENCES bank_line (id),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL
) STRICT;
