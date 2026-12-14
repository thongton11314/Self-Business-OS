-- Automatic cycle top-up (#331; board 41, decision 0039). Off until the owner
-- turns it on; the canister's own ICP account is funded only by the owner and
-- only ever pays the cycles minting canister for this canister's cycles.
CREATE TABLE topup_setting (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    enabled           INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    threshold_days    INTEGER NOT NULL,
    amount_e8s        INTEGER NOT NULL,
    monthly_limit_e8s INTEGER NOT NULL,
    updated_by        TEXT    NOT NULL,
    updated_at_ns     INTEGER NOT NULL
) STRICT;

-- Every top-up, skip and failure. A transfer whose notify hasn't been confirmed
-- stays 'pending' with its block, so the notify is retried and no ICP is lost.
CREATE TABLE topup_event (
    id          INTEGER PRIMARY KEY,
    at_ns       INTEGER NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('pending', 'done', 'skip', 'fail')),
    month       TEXT    NOT NULL,
    amount_e8s  INTEGER NOT NULL DEFAULT 0,
    block_index INTEGER,
    cycles      INTEGER,
    reason      TEXT    NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX topup_event_month ON topup_event (month, kind);
