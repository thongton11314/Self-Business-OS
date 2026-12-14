-- The identity link (#394, decisions 0045 and 0046 Q2). Beside each sign-in
-- (principal) the app keeps which provider the person signed in with and that
-- provider's verified email, as Internet Identity signed them. It is never used
-- to sign in or to authorize a call on ICP; it exists so an emailed invite can
-- only be redeemed by the person who owns that email, and so people could be
-- matched again after a future move off ICP (0045's rules). Nobody writes it by
-- hand: only a verified sign-in does.
CREATE TABLE identity_link (
    principal     TEXT    PRIMARY KEY,
    provider      TEXT    NOT NULL CHECK (provider IN ('google', 'apple', 'microsoft')),
    email         TEXT    NOT NULL,
    first_at_ns   INTEGER NOT NULL,
    verified_at_ns INTEGER NOT NULL
) STRICT;

-- Earlier provider and email pairs of a sign-in, kept when a newer one replaces them.
CREATE TABLE identity_link_history (
    id          INTEGER PRIMARY KEY,
    principal   TEXT    NOT NULL,
    provider    TEXT    NOT NULL,
    email       TEXT    NOT NULL,
    from_ns     INTEGER NOT NULL,
    until_ns    INTEGER NOT NULL
) STRICT;
CREATE INDEX identity_link_history_by_principal ON identity_link_history (principal, until_ns);

-- An invite with no email (a text or QR link) no longer grants access on its
-- own: the first sign-in that opens it is held here until a manager lets them in.
ALTER TABLE staff_invite ADD COLUMN joined_by TEXT;
ALTER TABLE staff_invite ADD COLUMN joined_at_ns INTEGER;
