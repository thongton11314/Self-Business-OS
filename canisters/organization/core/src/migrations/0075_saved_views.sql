-- Saved dashboard views and shared links (#327; board 39, decision 0038).
-- A view keeps a dashboard and its filters, never numbers: whoever opens it
-- sees only what their own access allows.
CREATE TABLE saved_view (
    id            INTEGER PRIMARY KEY,
    owner         TEXT    NOT NULL,
    -- "saved:<id>" or "template:<key>", as dashboards name them.
    dashboard     TEXT    NOT NULL,
    name          TEXT    NOT NULL,
    -- YYYYMM, or NULL for "this month" whenever it is opened.
    period        INTEGER,
    company_id    INTEGER,
    location_id   INTEGER,
    client_id     INTEGER,
    shared        INTEGER NOT NULL DEFAULT 0 CHECK (shared IN (0, 1)),
    created_at_ns INTEGER NOT NULL,
    deleted_at_ns INTEGER
);

CREATE INDEX saved_view_owner ON saved_view (owner, deleted_at_ns);
CREATE INDEX saved_view_dashboard ON saved_view (dashboard, deleted_at_ns);
