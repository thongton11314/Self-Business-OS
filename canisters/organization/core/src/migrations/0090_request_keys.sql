-- Safe retries for money saves (#456, decision 0057): the browser sends a
-- random key with a save; the same person sending the same request with the
-- same key within 24 hours gets the first reply back instead of a second
-- save. The reply is the Candid-encoded result; the digest is of the request.
CREATE TABLE request_key (
    actor TEXT NOT NULL,
    request_key TEXT NOT NULL,
    method TEXT NOT NULL,
    digest BLOB NOT NULL,
    reply BLOB NOT NULL,
    at_ns INTEGER NOT NULL,
    PRIMARY KEY (actor, request_key)
) WITHOUT ROWID;
CREATE INDEX request_key_at ON request_key (at_ns);
