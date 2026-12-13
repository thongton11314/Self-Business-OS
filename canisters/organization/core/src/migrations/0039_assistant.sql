-- Ask Business OS (#105; decision 0015). Owned by `bos_core::assistant`.

-- One row: the switch, the model, the per-person daily limit and the monthly
-- spend cap in cents (0 = paused until the owner sets one).
CREATE TABLE assistant_setting (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    enabled           INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    model             TEXT    NOT NULL,
    daily_limit       INTEGER NOT NULL CHECK (daily_limit BETWEEN 1 AND 500),
    monthly_cap_cents INTEGER NOT NULL CHECK (monthly_cap_cents BETWEEN 0 AND 1000000),
    updated_by        TEXT    NOT NULL,
    updated_at_ns     INTEGER NOT NULL
) STRICT;

-- Roles the assistant is turned off for.
CREATE TABLE assistant_role_off (
    role TEXT PRIMARY KEY NOT NULL
) STRICT, WITHOUT ROWID;

-- Use per person per day (organization's local date): questions asked, model
-- calls, tokens, and the estimated cost in millionths of a dollar. No words.
CREATE TABLE assistant_usage (
    day           TEXT    NOT NULL,
    actor         TEXT    NOT NULL,
    questions     INTEGER NOT NULL DEFAULT 0,
    requests      INTEGER NOT NULL DEFAULT 0,
    input_tokens  INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cost_micros   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (day, actor)
) STRICT, WITHOUT ROWID;
