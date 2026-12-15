-- Clock-in check (#444, decision 0055): a place may ask each clock-in to be
-- confirmed with the phone's own Face ID or fingerprint (a passkey for this app)
-- or a front-camera photo. A missed check never blocks: it is recorded here.
ALTER TABLE time_entry ADD COLUMN check_kind TEXT NOT NULL DEFAULT 'none'
    CHECK (check_kind IN ('none', 'passkey', 'photo', 'unchecked'));
-- The first clock-in with a passkey set up after an earlier one (a new phone).
ALTER TABLE time_entry ADD COLUMN check_new_device INTEGER NOT NULL DEFAULT 0
    CHECK (check_new_device IN (0, 1));
-- Why a clock-in at a checked place wasn't checked.
ALTER TABLE time_entry ADD COLUMN check_reason TEXT;

-- Places that check; a place with no row (and no checked ancestor) doesn't.
CREATE TABLE clock_check_place (
    place_id      INTEGER PRIMARY KEY REFERENCES node (id),
    mode          TEXT    NOT NULL CHECK (mode IN ('passkey', 'photo')),
    updated_by    TEXT    NOT NULL,
    updated_at_ns INTEGER NOT NULL
) STRICT;

-- A person's passkeys for clock-in: only the public key, never anything about
-- their face or finger, which stays on the phone.
CREATE TABLE clock_passkey (
    id             INTEGER PRIMARY KEY,
    person_id      INTEGER NOT NULL REFERENCES person (id),
    credential_id  BLOB    NOT NULL UNIQUE,
    -- Uncompressed P-256 point (65 bytes).
    public_key     BLOB    NOT NULL,
    rp_id          TEXT    NOT NULL,
    -- Set up while the person already had one: its first clock-in is flagged.
    extra          INTEGER NOT NULL CHECK (extra IN (0, 1)),
    sign_count     INTEGER NOT NULL DEFAULT 0,
    created_at_ns  INTEGER NOT NULL,
    last_used_ns   INTEGER
) STRICT;
CREATE INDEX clock_passkey_person ON clock_passkey (person_id);

-- One-time challenges; only their SHA-256 is kept.
CREATE TABLE clock_challenge (
    digest        BLOB    PRIMARY KEY,
    person_id     INTEGER NOT NULL REFERENCES person (id),
    purpose       TEXT    NOT NULL CHECK (purpose IN ('register', 'clock_in')),
    expires_at_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX clock_challenge_person ON clock_challenge (person_id);

-- Clock-in photos, deleted 30 days after they were taken.
CREATE TABLE clock_photo (
    entry_id     INTEGER PRIMARY KEY REFERENCES time_entry (id),
    bytes        BLOB    NOT NULL,
    delete_at_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX clock_photo_delete ON clock_photo (delete_at_ns);
