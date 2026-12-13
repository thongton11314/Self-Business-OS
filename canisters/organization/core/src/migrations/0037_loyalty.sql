-- Loyalty measures (#94) and customers per year for Insights (#99), worked out
-- once a day by the hourly timer for the organization, each company and each
-- office or location (`node_id`), so the screens read a few rows instead of
-- every sale. Owned by `bos_core::loyalty`. `day` is the organization's local
-- date the row was worked out for.

CREATE TABLE loyalty_metric (
    node_id               INTEGER PRIMARY KEY REFERENCES node (id),
    day                   TEXT    NOT NULL,
    repeat_base           INTEGER NOT NULL,
    repeat_returned       INTEGER NOT NULL,
    repeat_base_prior     INTEGER NOT NULL,
    repeat_returned_prior INTEGER NOT NULL,
    customers_12m         INTEGER NOT NULL,
    visits_12m            INTEGER NOT NULL,
    orders_12m            INTEGER NOT NULL,
    sales_12m_cents       INTEGER NOT NULL,
    customers_all         INTEGER NOT NULL,
    lifetime_cents        INTEGER NOT NULL,
    updated_at_ns         INTEGER NOT NULL
) STRICT;

-- New and returning customers by month, the last 12 months.
CREATE TABLE loyalty_month (
    node_id   INTEGER NOT NULL REFERENCES node (id),
    period    INTEGER NOT NULL,
    new_customers       INTEGER NOT NULL,
    returning_customers INTEGER NOT NULL,
    PRIMARY KEY (node_id, period)
) STRICT, WITHOUT ROWID;

-- Every at-risk customer for the place (names are read from `customer` when
-- shown, so an erased customer drops out at once).
CREATE TABLE loyalty_at_risk (
    node_id        INTEGER NOT NULL REFERENCES node (id),
    customer_id    INTEGER NOT NULL REFERENCES customer (id),
    last_visit     TEXT    NOT NULL,
    days_since     INTEGER NOT NULL,
    usual_gap_days INTEGER NOT NULL,
    visits         INTEGER NOT NULL,
    lifetime_cents INTEGER NOT NULL,
    PRIMARY KEY (node_id, customer_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX loyalty_at_risk_spend ON loyalty_at_risk (node_id, lifetime_cents DESC);

-- Distinct point-of-sale customers per calendar year.
CREATE TABLE customer_year (
    node_id   INTEGER NOT NULL REFERENCES node (id),
    year      INTEGER NOT NULL,
    customers INTEGER NOT NULL,
    PRIMARY KEY (node_id, year)
) STRICT, WITHOUT ROWID;
