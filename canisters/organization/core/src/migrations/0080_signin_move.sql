-- Moving a lost sign-in to a new device (#376, decision 0043). The owner makes
-- a one-time link for a person; whoever opens it signed in on a new device (with
-- no access yet) takes over that person's grants and directory link, and the
-- old sign-in loses all access. Only the code's SHA-256 is kept, cleared once
-- used or replaced.
CREATE TABLE signin_move (
    id              INTEGER PRIMARY KEY,
    from_principal  TEXT    NOT NULL,
    code_sha256     BLOB    UNIQUE CHECK (code_sha256 IS NULL OR length(code_sha256) = 32),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    expires_at_ns   INTEGER NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('open', 'done', 'replaced')),
    to_principal    TEXT,
    done_at_ns      INTEGER
) STRICT;
CREATE INDEX signin_move_from ON signin_move (from_principal, status);
