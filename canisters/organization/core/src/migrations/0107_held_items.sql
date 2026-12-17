-- Keys, company cards, equipment, cash drawers and uniforms each person holds
-- (#586, decision 0075, board 93). An item belongs to a place; a holding is one
-- person having it, from when it was handed over until it is closed.

CREATE TABLE held_item (
    id             INTEGER PRIMARY KEY,
    place_id       INTEGER NOT NULL REFERENCES node (id),
    kind           TEXT    NOT NULL CHECK (kind IN ('key', 'card', 'equipment', 'cash_drawer', 'uniform', 'other')),
    label          TEXT    NOT NULL,
    -- What it costs to replace, in cents; none when unknown.
    value_cents    INTEGER CHECK (value_cents IS NULL OR value_cents >= 0),
    serial         TEXT,
    -- Company cards only, and never more than the last 4 digits.
    card_last4     TEXT    CHECK (card_last4 IS NULL OR (kind = 'card' AND length(card_last4) = 4
                                  AND card_last4 NOT GLOB '*[^0-9]*')),
    -- Written off, or no longer used.
    archived       INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;
CREATE INDEX held_item_place ON held_item (place_id, archived);

CREATE TABLE holding (
    id               INTEGER PRIMARY KEY,
    item_id          INTEGER NOT NULL REFERENCES held_item (id),
    person_id        INTEGER NOT NULL REFERENCES person (id),
    given_by         TEXT    NOT NULL,
    given_at_ns      INTEGER NOT NULL,
    -- The local date it is handed over: today, or the start date for someone
    -- who hasn't started yet.
    given_on         TEXT    NOT NULL,
    -- The person said on their phone that they have it.
    confirmed_at_ns  INTEGER,
    status           TEXT    NOT NULL DEFAULT 'held'
                     CHECK (status IN ('held', 'returned', 'not_returned', 'written_off')),
    closed_by        TEXT,
    closed_at_ns     INTEGER,
    note             TEXT
) STRICT;
-- One holder at a time.
CREATE UNIQUE INDEX holding_open ON holding (item_id) WHERE status = 'held';
CREATE INDEX holding_person ON holding (person_id, status);
