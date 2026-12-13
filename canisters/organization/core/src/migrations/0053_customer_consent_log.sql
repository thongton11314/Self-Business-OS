-- Dated consent log for customer texts and email (#186; TCPA, CAN-SPAM).
-- One row per change of a customer's marketing or reminders consent: given or
-- withdrawn, when, how and who recorded it. The customer id only, never contact
-- details, so the rows stay after a customer is deleted on request.
CREATE TABLE customer_consent (
    id           INTEGER PRIMARY KEY,
    customer_id  INTEGER NOT NULL REFERENCES customer (id),
    kind         TEXT    NOT NULL CHECK (kind IN ('marketing', 'reminders')),
    given        INTEGER NOT NULL CHECK (given IN (0, 1)),
    source       TEXT    NOT NULL CHECK (source IN
                     ('staff', 'booking', 'stop_reply', 'unsubscribe', 'deleted_on_request')),
    at_ns        INTEGER NOT NULL,
    recorded_by  TEXT    NOT NULL
) STRICT;
CREATE INDEX customer_consent_customer ON customer_consent (customer_id, at_ns);
