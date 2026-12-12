-- Point-of-sale connections and daily sales posting (#90; decision 0014, design
-- doc "Customers and sales, B2C"). Owned by the sales module (`bos_core::sales`).
-- Amounts are integer cents.

-- One point of sale per location, picked by the admin: Square (with the Square
-- location it reads) or a file import for any other point of sale.
CREATE TABLE pos_connection (
    unit_id                  INTEGER PRIMARY KEY REFERENCES node (id),
    provider                 TEXT    NOT NULL CHECK (provider IN ('square', 'file')),
    square_location_id       TEXT,
    default_business_line_id INTEGER REFERENCES business_line (id),
    updated_by               TEXT    NOT NULL,
    updated_at_ns            INTEGER NOT NULL,
    CHECK ((provider = 'square') = (square_location_id IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX pos_connection_square ON pos_connection (square_location_id)
    WHERE square_location_id IS NOT NULL;

-- Services and products seen on the point-of-sale menu, each tagged with a
-- business line so sales are tagged automatically.
CREATE TABLE pos_item (
    item_key         TEXT    PRIMARY KEY NOT NULL,
    name             TEXT    NOT NULL,
    business_line_id INTEGER REFERENCES business_line (id),
    first_seen_ns    INTEGER NOT NULL
) STRICT;

-- One row per sale (a Square order or a file line), for visits and customers.
CREATE TABLE pos_order (
    unit_id       INTEGER NOT NULL REFERENCES node (id),
    external_id   TEXT    NOT NULL,
    business_day  TEXT    NOT NULL,
    customer_ref  TEXT,
    total_cents   INTEGER NOT NULL,
    PRIMARY KEY (unit_id, external_id)
) STRICT;
CREATE INDEX pos_order_day ON pos_order (unit_id, business_day);
CREATE INDEX pos_order_customer ON pos_order (customer_ref, business_day) WHERE customer_ref IS NOT NULL;

-- Ledger-ready amounts, append only. A sale adds its amounts; a later change
-- (a late refund, a fee Square adds afterwards) adds only the difference.
-- `for_day` is the day the amount belongs to; `business_day` is the day it
-- posts with (the same, unless that day was already posted).
CREATE TABLE pos_entry (
    id               INTEGER PRIMARY KEY,
    unit_id          INTEGER NOT NULL REFERENCES node (id),
    external_id      TEXT    NOT NULL,
    bucket           TEXT    NOT NULL CHECK (bucket IN
                         ('sales', 'tax', 'tips', 'card', 'cash', 'other', 'fees',
                          'refunds_card', 'refunds_cash', 'refunds_other')),
    business_line_id INTEGER,
    for_day          TEXT    NOT NULL,
    business_day     TEXT    NOT NULL,
    amount_cents     INTEGER NOT NULL,
    posted           INTEGER NOT NULL DEFAULT 0 CHECK (posted IN (0, 1)),
    journal_id       INTEGER REFERENCES journal (id),
    created_at_ns    INTEGER NOT NULL
) STRICT;
CREATE INDEX pos_entry_order ON pos_entry (unit_id, external_id);
CREATE INDEX pos_entry_unposted ON pos_entry (unit_id, business_day) WHERE posted = 0;
CREATE INDEX pos_entry_day ON pos_entry (unit_id, business_day);

-- A location's posted day: its journal and the card deposit to expect.
CREATE TABLE pos_day (
    unit_id                INTEGER NOT NULL REFERENCES node (id),
    business_day           TEXT    NOT NULL,
    -- NULL when the day's amounts cancelled out.
    journal_id             INTEGER REFERENCES journal (id),
    entry_date             TEXT    NOT NULL,
    expected_deposit_cents INTEGER NOT NULL,
    posted_at_ns           INTEGER NOT NULL,
    PRIMARY KEY (unit_id, business_day)
) STRICT, WITHOUT ROWID;
