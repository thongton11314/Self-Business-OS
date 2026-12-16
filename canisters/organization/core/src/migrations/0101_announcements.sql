-- Announcements staff confirm they read (#628, decision 0081, board 114).

CREATE TABLE announcement (
    id              INTEGER PRIMARY KEY,
    title           TEXT    NOT NULL,
    body            TEXT    NOT NULL,
    -- 1: staff see "I've read it" and senders can remind who hasn't.
    ask_read        INTEGER NOT NULL CHECK (ask_read IN (0, 1)),
    -- 1: sending emails and notifies each person once.
    notify          INTEGER NOT NULL CHECK (notify IN (0, 1)),
    -- Last day it shows on Today (YYYY-MM-DD, organization time zone).
    show_until      TEXT    NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('draft', 'sent')),
    created_by      TEXT    NOT NULL,
    created_at_ns   INTEGER NOT NULL,
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    sent_by         TEXT,
    sent_at_ns      INTEGER,
    reminded_at_ns  INTEGER
) STRICT;
CREATE INDEX announcement_showing ON announcement (status, show_until);

-- Who it is for. No rows of a kind means all of that kind.
CREATE TABLE announcement_target (
    announcement_id INTEGER NOT NULL REFERENCES announcement (id),
    kind            TEXT    NOT NULL CHECK (kind IN ('company', 'place', 'title')),
    ref_id          INTEGER NOT NULL,
    PRIMARY KEY (announcement_id, kind, ref_id)
) STRICT;

-- "I've read it", once per person.
CREATE TABLE announcement_read (
    announcement_id INTEGER NOT NULL REFERENCES announcement (id),
    person_id       INTEGER NOT NULL REFERENCES person (id),
    read_at_ns      INTEGER NOT NULL,
    PRIMARY KEY (announcement_id, person_id)
) STRICT;
