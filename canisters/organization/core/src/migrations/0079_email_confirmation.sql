-- Email confirmation by one-time link (#369, decision 0042). A signed-in person
-- asks to confirm an address as theirs; the link's code is emailed, never
-- returned, and only its SHA-256 is kept (cleared once used). The newest
-- confirmed row is the person's confirmed email. It belongs to their sign-in,
-- not the staff directory, so nobody else can change it.
CREATE TABLE email_confirmation (
    id              INTEGER PRIMARY KEY,
    principal       TEXT    NOT NULL,
    address         TEXT    NOT NULL,
    code_sha256     BLOB    UNIQUE,
    created_at_ns   INTEGER NOT NULL,
    expires_at_ns   INTEGER NOT NULL,
    confirmed_at_ns INTEGER
) STRICT;
CREATE INDEX email_confirmation_by_principal ON email_confirmation (principal, created_at_ns);
