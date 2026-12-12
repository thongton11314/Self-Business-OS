-- Business setup catalogs (#74; design doc "Insights and growth tools", decision
-- 0013). Admins manage them; items are archived, never deleted, so old records
-- keep their names. Money is in cents, percentages in basis points (1% = 100).
CREATE TABLE job_title (
    id              INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    pay_type        TEXT    NOT NULL CHECK (pay_type IN ('hourly', 'salary')),
    -- Per hour for hourly titles, per year for salaried ones.
    pay_min_cents   INTEGER CHECK (pay_min_cents IS NULL OR pay_min_cents >= 0),
    pay_max_cents   INTEGER CHECK (pay_max_cents IS NULL OR pay_max_cents >= 0),
    billable        INTEGER NOT NULL CHECK (billable IN (0, 1)),
    bill_rate_cents INTEGER CHECK (bill_rate_cents IS NULL OR bill_rate_cents >= 0),
    cost_rate_cents INTEGER CHECK (cost_rate_cents IS NULL OR cost_rate_cents >= 0),
    default_role    TEXT    NOT NULL,
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX job_title_name ON job_title (lower(name)) WHERE archived = 0;

CREATE TABLE business_line (
    id              INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    started_on      TEXT,
    manager         TEXT,
    planned         INTEGER NOT NULL CHECK (planned IN (0, 1)),
    target_margin_bp INTEGER,
    -- Planning settings; NULL means "from the last 12 months of actuals".
    growth_bp       INTEGER,
    plan_margin_bp  INTEGER,
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX business_line_name ON business_line (lower(name)) WHERE archived = 0;

CREATE TABLE program (
    id              INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    kind            TEXT    NOT NULL CHECK (kind IN
                        ('promotion', 'campaign', 'launch', 'new_location', 'hiring_push', 'loyalty', 'membership')),
    starts_on       TEXT,
    -- NULL: open-ended or ongoing.
    ends_on         TEXT,
    budget_cents    INTEGER CHECK (budget_cents IS NULL OR budget_cents >= 0),
    applies_to      TEXT    NOT NULL DEFAULT '',
    owner_name      TEXT,
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;
