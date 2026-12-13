-- Dashboards (#101; design doc "Dashboards and charts", mockup board 8). An
-- admin builds a dashboard from library widgets and assigns it to roles. The
-- ready-made templates live in code; a saved dashboard can start from one.
CREATE TABLE dashboard (
    id              INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    template        TEXT,
    -- Role keys, comma separated (owner,location_manager).
    roles           TEXT    NOT NULL,
    allow_personal  INTEGER NOT NULL CHECK (allow_personal IN (0, 1)),
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by      TEXT    NOT NULL,
    updated_at_ns   INTEGER NOT NULL
) STRICT;

CREATE TABLE dashboard_widget (
    dashboard_id  INTEGER NOT NULL REFERENCES dashboard (id),
    position      INTEGER NOT NULL,
    widget        TEXT    NOT NULL,
    wide          INTEGER NOT NULL CHECK (wide IN (0, 1)),
    period_lock   TEXT    CHECK (period_lock IN ('this_month', 'last_month')),
    PRIMARY KEY (dashboard_id, position)
) STRICT, WITHOUT ROWID;

-- A person's own view: widgets hidden from and added to a dashboard
-- (`saved:<id>` or `template:<key>`), when the dashboard allows it.
CREATE TABLE dashboard_personal (
    principal      TEXT    NOT NULL,
    dashboard      TEXT    NOT NULL,
    hidden         TEXT    NOT NULL,
    added          TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL,
    PRIMARY KEY (principal, dashboard)
) STRICT, WITHOUT ROWID;
