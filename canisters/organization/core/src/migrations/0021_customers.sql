-- Customer records (#93; decisions 0014 and 0017 #1, design doc "Customers and
-- sales, B2C"). Owned by the customers module (`bos_core::customers`).
-- Phone and email stay readable inside the canister; only managers and the owner
-- see them, and every view is logged. Matching uses keyed hashes (blind index).

-- The blind index key: 32 random bytes made by the canister, never returned.
CREATE TABLE customer_key (
    id  INTEGER PRIMARY KEY CHECK (id = 1),
    key BLOB    NOT NULL CHECK (length(key) = 32)
) STRICT;

CREATE TABLE customer (
    id                INTEGER PRIMARY KEY,
    first_name        TEXT    NOT NULL,
    last_name         TEXT    NOT NULL DEFAULT '',
    -- Digits only, with the country code (US numbers get a leading 1).
    phone             TEXT,
    -- Trimmed and lowercased.
    email             TEXT,
    phone_index       BLOB,
    email_index       BLOB,
    home_unit_id      INTEGER REFERENCES node (id),
    consent_marketing INTEGER NOT NULL DEFAULT 0 CHECK (consent_marketing IN (0, 1)),
    consent_reminders INTEGER NOT NULL DEFAULT 0 CHECK (consent_reminders IN (0, 1)),
    created_at_ns     INTEGER NOT NULL,
    updated_at_ns     INTEGER NOT NULL,
    -- Set when deleted on request: names and contact are wiped, visits stay.
    erased_at_ns      INTEGER
) STRICT;
CREATE INDEX customer_phone ON customer (phone_index) WHERE phone_index IS NOT NULL;
CREATE INDEX customer_email ON customer (email_index) WHERE email_index IS NOT NULL;
CREATE INDEX customer_home ON customer (home_unit_id);
CREATE INDEX customer_name ON customer (lower(first_name));

-- Point-of-sale customer ids (`pos_order.customer_ref`) that belong to a customer.
-- Several ids can point to one customer (the same person in two Square accounts).
-- NULL: the point of sale no longer has that customer, so it isn't asked again.
CREATE TABLE customer_link (
    customer_ref TEXT    PRIMARY KEY NOT NULL,
    customer_id  INTEGER REFERENCES customer (id)
) STRICT, WITHOUT ROWID;
CREATE INDEX customer_link_customer ON customer_link (customer_id);
