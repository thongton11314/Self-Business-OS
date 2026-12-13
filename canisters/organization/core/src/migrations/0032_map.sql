-- Locations map (#102; design doc "Locations map", decision 0020 #3). Where each
-- office or location sits on the map, and which map the organization uses.
CREATE TABLE node_pin (
    node_id        INTEGER PRIMARY KEY REFERENCES node (id),
    -- Degrees times one million.
    lat_e6         INTEGER NOT NULL CHECK (lat_e6 BETWEEN -90000000 AND 90000000),
    lng_e6         INTEGER NOT NULL CHECK (lng_e6 BETWEEN -180000000 AND 180000000),
    source         TEXT    NOT NULL CHECK (source IN ('search', 'manual')),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;

CREATE TABLE map_setting (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    -- google: Google map once a key is connected; open: OpenStreetMap; off: list only.
    provider       TEXT    NOT NULL CHECK (provider IN ('google', 'open', 'off')),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL
) STRICT;
