-- Outside-service connections (#70; decision 0020 #4, design "Threats" #5).
-- The key is write-only: stored here on the confidential subnet, never returned
-- by any method or written to a log. Only its last four characters are kept apart
-- for the card. Connections that wait 24 hours (banks, payroll) start at
-- active_from_ns; the rest start at once.
CREATE TABLE integration (
    service          TEXT    PRIMARY KEY NOT NULL,
    secret           BLOB    NOT NULL,
    key_last4        TEXT    NOT NULL,
    -- Service settings as text (for email: the sender address).
    sender           TEXT,
    status           TEXT    NOT NULL CHECK (status IN ('untested', 'ok', 'error')),
    status_detail    TEXT,
    last_test_ns     INTEGER,
    active_from_ns   INTEGER NOT NULL,
    connected_by     TEXT    NOT NULL,
    connected_at_ns  INTEGER NOT NULL
) STRICT;

-- Where alerts for the owner go (every settings change, 0003 #9). Not a
-- secret, but personal data: shown to admins and the owner only.
CREATE TABLE notify_setting (
    key    TEXT PRIMARY KEY NOT NULL,
    value  TEXT NOT NULL
) STRICT;

-- Emails waiting to be sent, sent, or given up on. The body is removed once the
-- email is sent or abandoned; the row stays as a delivery record.
CREATE TABLE email_outbox (
    id               INTEGER PRIMARY KEY,
    kind             TEXT    NOT NULL,
    to_addr          TEXT    NOT NULL,
    subject          TEXT    NOT NULL,
    body_text        TEXT,
    body_html        TEXT,
    status           TEXT    NOT NULL CHECK (status IN ('queued', 'sent', 'failed')),
    attempts         INTEGER NOT NULL DEFAULT 0,
    next_attempt_ns  INTEGER NOT NULL,
    last_error       TEXT,
    provider_id      TEXT,
    created_at_ns    INTEGER NOT NULL,
    sent_at_ns       INTEGER
) STRICT;
CREATE INDEX email_outbox_due ON email_outbox (status, next_attempt_ns);
