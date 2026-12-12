-- Outside-service sync state (#41). One row per feed (for example one bank
-- account or one Square location): the cursor of the next page to fetch, whether
-- a run holds the lease, and totals. A page is applied in one transaction with its
-- cursor, so an interrupted run resumes from the last saved cursor.
CREATE TABLE sync_feed (
    feed              TEXT    PRIMARY KEY NOT NULL,
    cursor            TEXT,
    caught_up         INTEGER NOT NULL DEFAULT 0 CHECK (caught_up IN (0, 1)),
    lease_until_ns    INTEGER,
    last_run_ns       INTEGER,
    last_error        TEXT,
    pages             INTEGER NOT NULL DEFAULT 0,
    items             INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Every outside item already stored, by feed and the provider's own id, with a
-- digest of its content. Replaying a page stores nothing twice; a provider edit
-- (new digest) is passed on as a change.
CREATE TABLE sync_seen (
    feed           TEXT    NOT NULL REFERENCES sync_feed (feed),
    external_id    TEXT    NOT NULL,
    digest         BLOB    NOT NULL CHECK (length(digest) = 32),
    first_seen_ns  INTEGER NOT NULL,
    PRIMARY KEY (feed, external_id)
) STRICT, WITHOUT ROWID;
