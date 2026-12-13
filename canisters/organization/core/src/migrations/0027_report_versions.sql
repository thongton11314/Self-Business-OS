-- Frozen month-end report versions and the CPA package (#98; design doc module
-- 11, decision 0016 for sales tax). Owned by `bos_core::report_versions`.
-- A version is taken when a month is hard closed (the sign-off) and never
-- changes: the triggers below refuse every update and delete. Reopening and
-- closing the month again adds the next version; earlier ones stay.

CREATE TABLE report_version (
    id               INTEGER PRIMARY KEY,
    legal_entity_id  INTEGER NOT NULL REFERENCES node (id),
    period           INTEGER NOT NULL,
    version_no       INTEGER NOT NULL CHECK (version_no >= 1),
    basis            TEXT    NOT NULL CHECK (basis IN ('accrual', 'cash')),
    signed_off_by    TEXT    NOT NULL,
    signed_off_at_ns INTEGER NOT NULL,
    -- SHA-256 over the version's numbers, shown in the package so a printed
    -- copy can be matched to the version it came from.
    content_sha256   BLOB    NOT NULL CHECK (length(content_sha256) = 32),
    UNIQUE (legal_entity_id, period, version_no)
) STRICT;

-- Statement lines. `sheet`: pnl (the month), pnl_ytd (fiscal year to date),
-- balance_sheet (at month end), cash_flow (the month).
CREATE TABLE report_version_line (
    version_id   INTEGER NOT NULL REFERENCES report_version (id),
    sheet        TEXT    NOT NULL CHECK (sheet IN ('pnl', 'pnl_ytd', 'balance_sheet', 'cash_flow')),
    position     INTEGER NOT NULL,
    section      TEXT    NOT NULL,
    code         TEXT    NOT NULL,
    name         TEXT    NOT NULL,
    amount_cents INTEGER NOT NULL,
    PRIMARY KEY (version_id, sheet, position)
) STRICT;

CREATE TABLE report_version_total (
    version_id   INTEGER NOT NULL REFERENCES report_version (id),
    sheet        TEXT    NOT NULL,
    name         TEXT    NOT NULL,
    amount_cents INTEGER NOT NULL,
    PRIMARY KEY (version_id, sheet, name)
) STRICT;

-- Sales tax collected by state and location for the month, from point-of-sale data.
CREATE TABLE report_version_tax (
    version_id   INTEGER NOT NULL REFERENCES report_version (id),
    position     INTEGER NOT NULL,
    state        TEXT    NOT NULL,
    unit_id      INTEGER NOT NULL,
    unit_name    TEXT    NOT NULL,
    sales_cents  INTEGER NOT NULL,
    tax_cents    INTEGER NOT NULL,
    PRIMARY KEY (version_id, position)
) STRICT;

CREATE TRIGGER report_version_no_update BEFORE UPDATE ON report_version
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_no_delete BEFORE DELETE ON report_version
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_line_no_update BEFORE UPDATE ON report_version_line
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_line_no_delete BEFORE DELETE ON report_version_line
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_total_no_update BEFORE UPDATE ON report_version_total
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_total_no_delete BEFORE DELETE ON report_version_total
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_tax_no_update BEFORE UPDATE ON report_version_tax
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
CREATE TRIGGER report_version_tax_no_delete BEFORE DELETE ON report_version_tax
BEGIN SELECT RAISE(ABORT, 'report versions never change'); END;
