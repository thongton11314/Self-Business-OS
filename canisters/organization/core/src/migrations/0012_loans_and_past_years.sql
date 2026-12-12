-- Loans and past-year totals (#74; design doc "Insights and growth tools",
-- decision 0013). Money data: owner only. Business OS never makes payments, and
-- past-year totals are for charts only: they never post to the books.
CREATE TABLE loan (
    id                 INTEGER PRIMARY KEY,
    name               TEXT    NOT NULL,
    lender             TEXT    NOT NULL,
    balance_cents      INTEGER NOT NULL CHECK (balance_cents >= 0),
    -- Lines of credit: the most that can be drawn.
    credit_limit_cents INTEGER CHECK (credit_limit_cents IS NULL OR credit_limit_cents >= 0),
    variable_rate      INTEGER NOT NULL CHECK (variable_rate IN (0, 1)),
    ends_on            TEXT,
    pays_for           TEXT    NOT NULL DEFAULT '',
    archived           INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by         TEXT    NOT NULL,
    updated_at_ns      INTEGER NOT NULL
) STRICT;

-- Rate and payment from a date on; the latest one on or before a day applies.
-- payment_cents NULL means interest only.
CREATE TABLE loan_terms (
    loan_id       INTEGER NOT NULL REFERENCES loan (id),
    effective_on  TEXT    NOT NULL,
    rate_bp       INTEGER NOT NULL CHECK (rate_bp BETWEEN 0 AND 10000),
    payment_cents INTEGER CHECK (payment_cents IS NULL OR payment_cents >= 0),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL,
    PRIMARY KEY (loan_id, effective_on)
) STRICT;

-- Monthly P&L totals per location from before go-live, for trend charts.
CREATE TABLE past_month (
    period          INTEGER NOT NULL CHECK (period BETWEEN 200001 AND 210012),
    node_id         INTEGER NOT NULL REFERENCES node (id),
    line            TEXT    NOT NULL CHECK (line IN ('revenue', 'labor', 'rent', 'other_costs')),
    amount_cents    INTEGER NOT NULL,
    PRIMARY KEY (period, node_id, line)
) STRICT;

-- Optional counts per month and location.
CREATE TABLE past_month_counts (
    period    INTEGER NOT NULL,
    node_id   INTEGER NOT NULL REFERENCES node (id),
    customers INTEGER CHECK (customers IS NULL OR customers >= 0),
    staff     INTEGER CHECK (staff IS NULL OR staff >= 0),
    PRIMARY KEY (period, node_id)
) STRICT;
