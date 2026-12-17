//! Numbered schema migrations, applied in `init` and `post_upgrade`.
//!
//! Rules: never edit or reorder a released migration; add a new one. Each must fit
//! well inside ICP's 300B-instruction upgrade limit, so large data rewrites run as
//! timer jobs instead. The whole upgrade is one message, so a failed migration traps
//! and ICP rolls the canister back to the old code and data.

use crate::{audit, CoreResult, Ctx};
use rusqlite::Connection;

/// Every migration, in order. The number is the schema version it produces.
pub const MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("migrations/0001_audit.sql")),
    (2, include_str!("migrations/0002_organization.sql")),
    (3, include_str!("migrations/0003_access.sql")),
    (4, include_str!("migrations/0004_ledger.sql")),
    (5, include_str!("migrations/0005_owner_invite.sql")),
    (6, include_str!("migrations/0006_sync.sql")),
    (7, include_str!("migrations/0007_integrations.sql")),
    (8, include_str!("migrations/0008_invitations.sql")),
    (9, include_str!("migrations/0009_approval_limits.sql")),
    (10, include_str!("migrations/0010_setup.sql")),
    (11, include_str!("migrations/0011_catalogs.sql")),
    (12, include_str!("migrations/0012_loans_and_past_years.sql")),
    (13, include_str!("migrations/0013_periods.sql")),
    (14, include_str!("migrations/0014_bank.sql")),
    (15, include_str!("migrations/0015_sales.sql")),
    (16, include_str!("migrations/0016_people.sql")),
    (17, include_str!("migrations/0017_time.sql")),
    (18, include_str!("migrations/0018_timesheets.sql")),
    (19, include_str!("migrations/0019_invoices.sql")),
    (20, include_str!("migrations/0020_files.sql")),
    (21, include_str!("migrations/0021_claims.sql")),
    (22, include_str!("migrations/0022_customers.sql")),
    (23, include_str!("migrations/0023_bills.sql")),
    (24, include_str!("migrations/0024_claim_approvals.sql")),
    (25, include_str!("migrations/0025_home.sql")),
    (26, include_str!("migrations/0026_shares.sql")),
    (27, include_str!("migrations/0027_report_versions.sql")),
    (28, include_str!("migrations/0028_tasks.sql")),
    (29, include_str!("migrations/0029_dashboards.sql")),
    (30, include_str!("migrations/0030_digest.sql")),
    (31, include_str!("migrations/0031_pos_file.sql")),
    (32, include_str!("migrations/0032_map.sql")),
    (33, include_str!("migrations/0033_bank_feeds.sql")),
    (34, include_str!("migrations/0034_bank_matching.sql")),
    (35, include_str!("migrations/0035_bank_reconciliation.sql")),
    (36, include_str!("migrations/0036_cash_drawers.sql")),
    (37, include_str!("migrations/0037_loyalty.sql")),
    (38, include_str!("migrations/0038_comments.sql")),
    (39, include_str!("migrations/0039_assistant.sql")),
    (40, include_str!("migrations/0040_ops.sql")),
    (41, include_str!("migrations/0041_hiring.sql")),
    (42, include_str!("migrations/0042_plaid.sql")),
    (43, include_str!("migrations/0043_sensitive.sql")),
    (44, include_str!("migrations/0044_petty_cash.sql")),
    (45, include_str!("migrations/0045_bill_hands.sql")),
    (46, include_str!("migrations/0046_petty_cash_review.sql")),
    (47, include_str!("migrations/0047_export_key_wait.sql")),
    (48, include_str!("migrations/0048_invoice_links.sql")),
    (49, include_str!("migrations/0049_bank_second_person.sql")),
    (50, include_str!("migrations/0050_feed_accounts.sql")),
    (51, include_str!("migrations/0051_work_email_confirmed.sql")),
    (52, include_str!("migrations/0052_adjustable_roles.sql")),
    (53, include_str!("migrations/0053_customer_consent_log.sql")),
    (54, include_str!("migrations/0054_payroll_periods.sql")),
    (55, include_str!("migrations/0055_payroll_export.sql")),
    (56, include_str!("migrations/0056_payroll_register.sql")),
    (57, include_str!("migrations/0057_payroll_time_off.sql")),
    (58, include_str!("migrations/0058_sensitive_history.sql")),
    (59, include_str!("migrations/0059_cash_pay.sql")),
    (60, include_str!("migrations/0060_access_review.sql")),
    (61, include_str!("migrations/0061_authenticator_codes.sql")),
    (62, include_str!("migrations/0062_intercompany.sql")),
    (63, include_str!("migrations/0063_budgets.sql")),
    (64, include_str!("migrations/0064_budget_alerts.sql")),
    (65, include_str!("migrations/0065_bank_transfers.sql")),
    (66, include_str!("migrations/0066_bank_checks.sql")),
    (67, include_str!("migrations/0067_bill_repeats.sql")),
    (68, include_str!("migrations/0068_retainers.sql")),
    (69, include_str!("migrations/0069_rule_suggestions.sql")),
    (70, include_str!("migrations/0070_scenarios.sql")),
    (71, include_str!("migrations/0071_regions.sql")),
    (72, include_str!("migrations/0072_client_sites.sql")),
    (73, include_str!("migrations/0073_cycle_topup.sql")),
    (74, include_str!("migrations/0074_directives.sql")),
    (75, include_str!("migrations/0075_reviews.sql")),
    (76, include_str!("migrations/0076_ownership_handover.sql")),
    (77, include_str!("migrations/0077_saved_views.sql")),
    (78, include_str!("migrations/0078_invite_language.sql")),
    (79, include_str!("migrations/0079_email_confirmation.sql")),
    (80, include_str!("migrations/0080_signin_move.sql")),
    (81, include_str!("migrations/0081_time_off_requests.sql")),
    (82, include_str!("migrations/0082_identity_link.sql")),
    (83, include_str!("migrations/0083_role_change.sql")),
    (84, include_str!("migrations/0084_profile_picture.sql")),
    (85, include_str!("migrations/0085_pins.sql")),
    (86, include_str!("migrations/0086_month_review.sql")),
    (87, include_str!("migrations/0087_co_owners.sql")),
    (88, include_str!("migrations/0088_admin_removal.sql")),
    (89, include_str!("migrations/0089_work_style.sql")),
    (90, include_str!("migrations/0090_request_keys.sql")),
    (91, include_str!("migrations/0091_clock_check.sql")),
    (92, include_str!("migrations/0092_time_fixes.sql")),
    (93, include_str!("migrations/0093_auto_clock_out.sql")),
    (94, include_str!("migrations/0094_shifts.sql")),
    (95, include_str!("migrations/0095_push.sql")),
    (96, include_str!("migrations/0096_upgrade_log.sql")),
    (97, include_str!("migrations/0097_job_moves.sql")),
    (98, include_str!("migrations/0098_late_grace.sql")),
    (99, include_str!("migrations/0099_performance_reviews.sql")),
    (100, include_str!("migrations/0100_hr_checklists.sql")),
    (101, include_str!("migrations/0101_announcements.sql")),
    (102, include_str!("migrations/0102_training.sql")),
    (103, include_str!("migrations/0103_training_progress.sql")),
    (104, include_str!("migrations/0104_training_signoff.sql")),
    (105, include_str!("migrations/0105_self_approval.sql")),
    (106, include_str!("migrations/0106_shift_requests.sql")),
    (107, include_str!("migrations/0107_held_items.sql")),
    (108, include_str!("migrations/0108_licenses.sql")),
    (109, include_str!("migrations/0109_hr_documents.sql")),
    (110, include_str!("migrations/0110_job_changes.sql")),
    (
        111,
        include_str!("migrations/0111_bank_match_by_creator.sql"),
    ),
    (112, include_str!("migrations/0112_difference_rules.sql")),
    (113, include_str!("migrations/0113_reconcile_ticks.sql")),
    (114, include_str!("migrations/0114_outside_assistant.sql")),
];

/// Migrations that rebuild a table other tables point at. SQLite needs foreign
/// keys off for that, and the switch only works outside a transaction, so the
/// runner turns them off around these, checks every reference before commit and
/// always turns them back on.
const REBUILDS: &[u32] = &[71];

/// Data steps that need Rust, run right after a migration's SQL in the same
/// transaction.
fn after(tx: &Connection, ctx: &Ctx, version: u32) -> CoreResult<()> {
    if version == 4 {
        // Companies created before the ledger get the template chart.
        crate::ledger::seed_missing_charts(tx, ctx)?;
    }
    Ok(())
}

/// Latest schema version this code knows.
pub fn latest() -> u32 {
    MIGRATIONS.last().map(|m| m.0).unwrap_or(0)
}

/// Current schema version of the database (0 when empty).
pub fn current(conn: &Connection) -> CoreResult<u32> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migration (
             version       INTEGER PRIMARY KEY,
             applied_at_ns INTEGER NOT NULL
         ) STRICT;",
    )?;
    let v: Option<u32> = conn.query_row("SELECT MAX(version) FROM schema_migration", [], |r| {
        r.get(0)
    })?;
    Ok(v.unwrap_or(0))
}

/// Applies every migration newer than the database, each recorded and audited.
/// Returns the versions applied.
pub fn run(conn: &mut Connection, ctx: &Ctx) -> CoreResult<Vec<u32>> {
    run_list(conn, ctx, MIGRATIONS)
}

/// The runner, over any list (tests pass their own to exercise N to N+1 and
/// failures).
fn run_list(conn: &mut Connection, ctx: &Ctx, list: &[(u32, &str)]) -> CoreResult<Vec<u32>> {
    let from = current(conn)?;
    let newest = list.last().map(|m| m.0).unwrap_or(0);
    if from > newest {
        return Err(crate::CoreError::Invalid(format!(
            "database schema {from} is newer than this code ({newest}); refusing to downgrade"
        )));
    }
    let mut applied = Vec::new();
    for (version, sql) in list.iter().filter(|(v, _)| *v > from) {
        let rebuild = REBUILDS.contains(version);
        let keys_on: bool = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
        if rebuild {
            conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
        }
        let done = crate::with_tx(conn, |tx| {
            tx.execute_batch(sql)?;
            if rebuild {
                let broken: i64 =
                    tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                        r.get(0)
                    })?;
                if broken > 0 {
                    return Err(crate::CoreError::Invalid(format!(
                        "migration {version} left {broken} broken references"
                    )));
                }
            }
            after(tx, ctx, *version)?;
            tx.execute(
                "INSERT INTO schema_migration (version, applied_at_ns) VALUES (?1, ?2)",
                (version, ctx.now_ns as i64),
            )?;
            audit::record(
                tx,
                ctx,
                &audit::Event::ok("schema.migrate").record(&format!("schema:{version}")),
            )?;
            Ok(())
        });
        if rebuild && keys_on {
            conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        }
        done?;
        applied.push(*version);
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_increasing_from_one() {
        for (i, (v, _)) in MIGRATIONS.iter().enumerate() {
            assert_eq!(*v as usize, i + 1, "migrations must be numbered 1, 2, 3...");
        }
    }

    #[test]
    fn runs_every_migration_once() {
        let mut c = Connection::open_in_memory().unwrap();
        let ctx = Ctx::system(1);
        assert_eq!(
            run(&mut c, &ctx).unwrap(),
            (1..=latest()).collect::<Vec<_>>()
        );
        assert_eq!(current(&c).unwrap(), latest());
        assert!(
            run(&mut c, &ctx).unwrap().is_empty(),
            "second run applies nothing"
        );
        assert_eq!(audit::count(&c).unwrap(), latest() as u64);
    }

    #[test]
    fn refuses_a_newer_database() {
        let mut c = Connection::open_in_memory().unwrap();
        run(&mut c, &Ctx::system(1)).unwrap();
        c.execute(
            "INSERT INTO schema_migration (version, applied_at_ns) VALUES (9999, 0)",
            [],
        )
        .unwrap();
        assert!(matches!(
            run(&mut c, &Ctx::system(2)),
            Err(crate::CoreError::Invalid(_))
        ));
    }

    const V1: (u32, &str) = (1, "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT);");

    fn table_exists(c: &Connection, name: &str) -> bool {
        c.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1",
            [name],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
            > 0
    }

    /// Audit events need the audit table: schema 0 here is "audit only".
    fn with_audit() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        run_list(&mut c, &Ctx::system(1), &[MIGRATIONS[0]]).unwrap();
        c.execute("DELETE FROM schema_migration", []).unwrap();
        c
    }

    #[test]
    fn rebuilding_node_keeps_every_place_and_reference() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let before = &MIGRATIONS[..MIGRATIONS.len() - 1];
        let rebuild = REBUILDS[0];
        let upto: Vec<(u32, &str)> = before
            .iter()
            .copied()
            .filter(|(v, _)| *v < rebuild)
            .collect();
        run_list(&mut c, &Ctx::system(1), &upto).unwrap();
        let root =
            crate::access::bootstrap_owner(&c, &Ctx::system(1), "owner", "Org", "America/Chicago")
                .unwrap();
        // Today's code expects today's schema, so the company goes in by hand.
        c.execute(
            "INSERT INTO node (parent_id, kind, name, time_zone, created_at_ns, updated_at_ns)
             VALUES (?1, 'legal_entity', 'Co', 'UTC', 0, 0)",
            [root],
        )
        .unwrap();
        let co = c.last_insert_rowid();
        c.execute(
            "INSERT INTO node (parent_id, kind, name, legal_entity_id, time_zone, created_at_ns,
                               updated_at_ns) VALUES (?1, 'location', 'L', ?1, 'UTC', 0, 0)",
            [co],
        )
        .unwrap();
        let nodes: i64 = c
            .query_row("SELECT count(*) FROM node", [], |r| r.get(0))
            .unwrap();
        run_list(&mut c, &Ctx::system(3), MIGRATIONS).unwrap();
        let after: i64 = c
            .query_row("SELECT count(*) FROM node", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after, nodes);
        let on: i64 = c
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(on, 1, "foreign keys are back on");
        // References into the rebuilt table still hold and are still checked.
        let grants: i64 = c
            .query_row(
                "SELECT count(*) FROM access_grant WHERE node_id = ?1",
                [root],
                |r| r.get(0),
            )
            .unwrap();
        assert!(grants > 0);
        assert!(c
            .execute(
                "INSERT INTO node_pin (node_id, lat_e6, lng_e6, source, updated_by, updated_at_ns)
                 VALUES (999999, 0, 0, 'manual', 'x', 0)",
                [],
            )
            .is_err());
        // A region holds no company.
        assert!(c
            .execute(
                "INSERT INTO node (parent_id, kind, name, legal_entity_id, time_zone,
                                   created_at_ns, updated_at_ns)
                 VALUES (?1, 'region', 'North', ?2, 'UTC', 0, 0)",
                [root, co],
            )
            .is_err());
        c.execute(
            "INSERT INTO node (parent_id, kind, name, time_zone, created_at_ns, updated_at_ns)
             VALUES (?1, 'region', 'North', 'UTC', 0, 0)",
            [root],
        )
        .unwrap();
    }

    #[test]
    fn upgrading_from_n_applies_only_n_plus_one_and_keeps_rows() {
        let mut c = with_audit();
        run_list(&mut c, &Ctx::system(1), &[V1]).unwrap();
        c.execute("INSERT INTO item (name) VALUES ('kept')", [])
            .unwrap();
        let events = audit::count(&c).unwrap();

        let v2 = (
            2,
            "ALTER TABLE item ADD COLUMN note TEXT NOT NULL DEFAULT '';",
        );
        let applied = run_list(&mut c, &Ctx::system(2), &[V1, v2]).unwrap();
        assert_eq!(applied, vec![2], "only the new migration runs");
        assert_eq!(current(&c).unwrap(), 2);
        assert_eq!(audit::count(&c).unwrap(), events + 1, "one audit event");
        let (name, note): (String, String) = c
            .query_row("SELECT name, note FROM item", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), note.as_str()), ("kept", ""));
    }

    #[test]
    fn a_failing_migration_leaves_nothing_behind() {
        let mut c = with_audit();
        run_list(&mut c, &Ctx::system(1), &[V1]).unwrap();
        c.execute("INSERT INTO item (name) VALUES ('kept')", [])
            .unwrap();
        let events = audit::count(&c).unwrap();

        // Creates a table, then fails part-way through.
        let bad = (
            2,
            "CREATE TABLE half (x INTEGER); INSERT INTO missing VALUES (1);",
        );
        assert!(run_list(&mut c, &Ctx::system(2), &[V1, bad]).is_err());
        assert!(
            !table_exists(&c, "half"),
            "the migration's table is rolled back"
        );
        assert_eq!(current(&c).unwrap(), 1, "no version recorded");
        assert_eq!(audit::count(&c).unwrap(), events, "no audit event");
        let kept: i64 = c
            .query_row("SELECT COUNT(*) FROM item", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 1);

        // A failure after the SQL (recording the version) also rolls back.
        c.execute_batch(
            "CREATE TRIGGER no_v2 BEFORE INSERT ON schema_migration WHEN NEW.version = 2
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
        let good = (2, "CREATE TABLE later (x INTEGER);");
        assert!(run_list(&mut c, &Ctx::system(3), &[V1, good]).is_err());
        assert!(!table_exists(&c, "later"));
        assert_eq!(audit::count(&c).unwrap(), events);
    }
}
