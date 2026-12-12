-- Staff invitations by email link or QR code (#71; design "Sign-in" linking,
-- "Joining the team"; 0003 #6, #9). An invite carries the role, place, mode and
-- optional end date of the grant it becomes. The code is random and only its
-- SHA-256 is stored; the first sign-in that presents it redeems it, once.
CREATE TABLE staff_invite (
    id               INTEGER PRIMARY KEY,
    -- Set when the code exists: at creation, or at approval for invites that
    -- need one first.
    code_sha256      BLOB    UNIQUE CHECK (code_sha256 IS NULL OR length(code_sha256) = 32),
    email            TEXT,
    role             TEXT    NOT NULL,
    node_id          INTEGER NOT NULL REFERENCES node (id),
    mode             TEXT    NOT NULL CHECK (mode IN ('operate', 'oversee')),
    grant_valid_to_ns INTEGER,
    status           TEXT    NOT NULL
                     CHECK (status IN ('awaiting_approval', 'open', 'redeemed', 'revoked')),
    expires_at_ns    INTEGER NOT NULL,
    created_by       TEXT    NOT NULL,
    created_at_ns    INTEGER NOT NULL,
    approved_by      TEXT,
    approved_at_ns   INTEGER,
    redeemed_by      TEXT,
    redeemed_at_ns   INTEGER,
    grant_id         INTEGER,
    revoked_by       TEXT,
    revoked_at_ns    INTEGER,
    email_id         INTEGER REFERENCES email_outbox (id)
) STRICT;
CREATE INDEX staff_invite_node ON staff_invite (node_id, status);
CREATE INDEX staff_invite_email ON staff_invite (email, status);

-- Failed redemption attempts per caller, in a sliding hour, to slow guessing.
CREATE TABLE invite_attempt (
    principal       TEXT    PRIMARY KEY NOT NULL,
    window_start_ns INTEGER NOT NULL,
    failures        INTEGER NOT NULL
) STRICT;
