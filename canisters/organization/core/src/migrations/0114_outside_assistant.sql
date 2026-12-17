-- Outside assistants through the gateway canister (#522, decision 0085).
-- Off until the owner turns it on; one row.
CREATE TABLE outside_assistant_setting (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    enabled       INTEGER NOT NULL,
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;

-- Tool calls per person per local day, for the daily limit.
CREATE TABLE outside_assistant_usage (
    day   TEXT    NOT NULL,
    actor TEXT    NOT NULL,
    calls INTEGER NOT NULL,
    PRIMARY KEY (day, actor)
) STRICT, WITHOUT ROWID;
