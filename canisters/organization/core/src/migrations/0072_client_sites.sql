-- Client job sites (#330; board 40, decision 0037): addresses on a client's
-- record, shown on the locations map. A pin is placed from the address search
-- or by hand; nobody's live location is ever stored.
CREATE TABLE client_site (
    id              INTEGER PRIMARY KEY,
    client_id       INTEGER NOT NULL REFERENCES client (id),
    name            TEXT    NOT NULL,
    address         TEXT    NOT NULL,
    lat_e6          INTEGER,
    lng_e6          INTEGER,
    next_visit_on   TEXT,
    next_visit_note TEXT    NOT NULL DEFAULT '',
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL,
    CHECK ((lat_e6 IS NULL) = (lng_e6 IS NULL))
) STRICT;
CREATE INDEX client_site_client ON client_site (client_id, archived);
