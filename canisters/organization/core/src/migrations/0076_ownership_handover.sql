-- Hand over ownership with a 72-hour wait (#326; board 38, decision 0038).
-- The owner offers, the new owner accepts with an authenticator code, and the
-- Owner role moves when the wait ends. Either side cancels until then.
CREATE TABLE ownership_handover (
    id              INTEGER PRIMARY KEY,
    from_principal  TEXT    NOT NULL,
    to_principal    TEXT    NOT NULL,
    -- What the old owner keeps afterwards.
    keep_as         TEXT    NOT NULL CHECK (keep_as IN ('admin', 'leave')),
    status          TEXT    NOT NULL CHECK (status IN
                        ('offered', 'accepted', 'done', 'cancelled', 'declined', 'expired')),
    started_at_ns   INTEGER NOT NULL,
    offer_ends_ns   INTEGER NOT NULL,
    accepted_at_ns  INTEGER,
    effective_at_ns INTEGER,
    closed_at_ns    INTEGER,
    closed_by       TEXT,
    CHECK (from_principal <> to_principal)
);

-- At most one handover open at a time.
CREATE UNIQUE INDEX ownership_handover_open ON ownership_handover ((1))
    WHERE status IN ('offered', 'accepted');
