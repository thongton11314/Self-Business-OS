-- Invoice links can be replaced or revoked, stop 90 days after the invoice is
-- paid in full, and each view is recorded (#212).
ALTER TABLE invoice ADD COLUMN paid_at_ns INTEGER;
UPDATE invoice SET paid_at_ns = (
    SELECT MAX(t) FROM (
        SELECT at_ns AS t FROM invoice_payment WHERE invoice_id = invoice.id
        UNION ALL
        SELECT at_ns AS t FROM invoice_credit WHERE invoice_id = invoice.id AND status = 'applied'
    )
) WHERE status = 'paid';
CREATE TABLE invoice_link_view (
    id            INTEGER PRIMARY KEY,
    invoice_id    INTEGER NOT NULL REFERENCES invoice (id),
    viewed_at_ns  INTEGER NOT NULL
) STRICT;
CREATE INDEX invoice_link_view_invoice ON invoice_link_view (invoice_id, viewed_at_ns);
