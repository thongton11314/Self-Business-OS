-- Role-shaped Home (#100; design doc "Owner experience", mockup boards 1, 3, 7).

-- Targets the owner sets for a company or one of its places: the margin a
-- place should make (a place without one uses its company's) and the cash
-- floor a company should stay above. NULL is "not set".
CREATE TABLE home_target (
    node_id          INTEGER PRIMARY KEY REFERENCES node (id),
    target_margin_bp INTEGER CHECK (target_margin_bp BETWEEN -10000 AND 10000),
    cash_floor_cents INTEGER CHECK (cash_floor_cents >= 0),
    updated_by       TEXT    NOT NULL,
    updated_at_ns    INTEGER NOT NULL
) STRICT;

-- Daily metrics per company, refreshed by a canister timer: cash at the end of
-- the day and the month to date. Home compares cash with a week and four weeks
-- ago from here; dashboards (#101) read it too.
CREATE TABLE daily_metric (
    legal_entity_id INTEGER NOT NULL REFERENCES node (id),
    day             TEXT    NOT NULL,
    cash_cents      INTEGER NOT NULL,
    revenue_cents   INTEGER NOT NULL,
    expense_cents   INTEGER NOT NULL,
    labor_cents     INTEGER NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    PRIMARY KEY (legal_entity_id, day)
) STRICT, WITHOUT ROWID;

-- Home reads overdue client invoices per place.
CREATE INDEX invoice_unit_status ON invoice (unit_id, status, due_date);
