-- Phone notifications by web push (#487, decision 0064).
-- One VAPID key for the app: the canister makes it on first use and the private
-- half never leaves this table (no endpoint returns it, no log shows it).
CREATE TABLE push_key (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    secret      BLOB    NOT NULL CHECK (length(secret) = 32),
    public      BLOB    NOT NULL CHECK (length(public) = 65),
    created_ns  INTEGER NOT NULL
) STRICT;

-- A phone (browser) that said "Allow": its address at the push service and the
-- keys its notifications are encrypted to. Each person keeps up to 5.
CREATE TABLE push_subscription (
    id          INTEGER PRIMARY KEY,
    principal   TEXT    NOT NULL,
    endpoint    TEXT    NOT NULL UNIQUE,
    p256dh      BLOB    NOT NULL CHECK (length(p256dh) = 65),
    auth        BLOB    NOT NULL CHECK (length(auth) = 16),
    label       TEXT    NOT NULL,
    created_ns  INTEGER NOT NULL,
    last_ok_ns  INTEGER
) STRICT;

CREATE INDEX push_subscription_principal ON push_subscription (principal);

-- Notifications waiting to be sent, one row per phone.
CREATE TABLE push_outbox (
    id              INTEGER PRIMARY KEY,
    subscription_id INTEGER NOT NULL,
    payload         TEXT    NOT NULL,
    created_ns      INTEGER NOT NULL,
    due_ns          INTEGER NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX push_outbox_due ON push_outbox (due_ns);
CREATE INDEX push_outbox_subscription ON push_outbox (subscription_id);
