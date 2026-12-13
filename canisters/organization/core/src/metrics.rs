//! Health numbers and post-deploy invariants (#42; pre-production review S10,
//! decision 0002 #8).
//!
//! Everything here is an aggregate: table sizes, sums and times. No names,
//! amounts of a single record, addresses or error texts from outside services
//! (they can carry personal data), only whether a feed has an error.
//!
//! [`invariants`] is what the smoke test checks after every deploy: each
//! company's posted journals balance (debits equal credits) and no table lost
//! rows against the counts taken before the deploy. [`metrics`] adds the
//! canister's own numbers for the owner and admins.

use crate::access::{self, cap};
use crate::{org, CoreError, CoreResult, Ctx};
use rusqlite::Connection;

/// One table's row count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRows {
    pub table: String,
    pub rows: u64,
}

/// A company whose posted lines don't balance (should never happen).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unbalanced {
    pub legal_entity_id: i64,
    /// Debits less credits over every posted line.
    pub difference_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invariants {
    /// True when every company's posted journals balance.
    pub books_balance: bool,
    pub unbalanced: Vec<Unbalanced>,
    /// Every table, by name.
    pub tables: Vec<TableRows>,
    /// The schema version (last migration applied).
    pub schema: u32,
}

/// How one outside feed's last run went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedStatus {
    /// `square:<id>`, `simplefin`, `plaid`: no personal data.
    pub feed: String,
    pub last_run_ns: Option<u64>,
    pub has_error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmailStatus {
    pub queued: u64,
    pub sent: u64,
    pub failed: u64,
    /// When the oldest email still waiting was queued.
    pub oldest_queued_ns: Option<u64>,
}

/// One method's update calls since the last upgrade (kept in memory).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodStat {
    pub method: String,
    pub calls: u64,
    pub errors: u64,
    pub instructions_total: u64,
    pub instructions_max: u64,
}

/// What the canister measures about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Runtime {
    pub cycles: u128,
    pub heap_bytes: u64,
    pub stable_bytes: u64,
    pub database_bytes: u64,
    /// Update calls since the last upgrade, busiest first.
    pub methods: Vec<MethodStat>,
    /// When the canister last started (install or upgrade).
    pub started_at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub runtime: Runtime,
    pub invariants: Invariants,
    pub feeds: Vec<FeedStatus>,
    pub email: EmailStatus,
    /// Denied calls recorded in the audit trail in the last 24 hours.
    pub denied_last_day: u64,
    pub audit_events: u64,
}

fn count(conn: &Connection, sql: &str) -> CoreResult<u64> {
    let n: i64 = conn.query_row(sql, [], |r| r.get(0))?;
    Ok(n.max(0) as u64)
}

/// Row counts of every table, by name.
pub fn table_rows(conn: &Connection) -> CoreResult<Vec<TableRows>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
         ORDER BY name",
    )?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    names
        .into_iter()
        .map(|table| {
            // The name comes from the schema itself; quote it all the same.
            let rows = count(
                conn,
                &format!("SELECT count(*) FROM \"{}\"", table.replace('"', "\"\"")),
            )?;
            Ok(TableRows { table, rows })
        })
        .collect()
}

/// The post-deploy checks: balanced books per company and the table sizes.
pub fn invariants(conn: &Connection) -> CoreResult<Invariants> {
    let mut stmt = conn.prepare(
        "SELECT j.legal_entity_id, sum(l.debit_cents) - sum(l.credit_cents)
         FROM journal_line l JOIN journal j ON j.id = l.journal_id
         WHERE j.status = 'posted'
         GROUP BY j.legal_entity_id
         HAVING sum(l.debit_cents) != sum(l.credit_cents)
         ORDER BY j.legal_entity_id",
    )?;
    let unbalanced = stmt
        .query_map([], |r| {
            Ok(Unbalanced {
                legal_entity_id: r.get(0)?,
                difference_cents: r.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Invariants {
        books_balance: unbalanced.is_empty(),
        unbalanced,
        tables: table_rows(conn)?,
        schema: crate::migrate::current(conn)?,
    })
}

/// Tables whose row count went down from `before` (a table that disappeared
/// counts as zero rows). New tables are fine.
pub fn shrunk(before: &[TableRows], after: &[TableRows]) -> Vec<String> {
    before
        .iter()
        .filter(|b| {
            let now = after
                .iter()
                .find(|a| a.table == b.table)
                .map_or(0, |a| a.rows);
            now < b.rows
        })
        .map(|b| b.table.clone())
        .collect()
}

fn feeds(conn: &Connection) -> CoreResult<Vec<FeedStatus>> {
    let mut out = Vec::new();
    for sql in [
        "SELECT feed, last_run_ns, last_error IS NOT NULL FROM sync_feed ORDER BY feed",
        "SELECT provider, last_run_ns, last_error IS NOT NULL FROM feed_state ORDER BY provider",
    ] {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FeedStatus {
                    feed: r.get(0)?,
                    last_run_ns: r.get::<_, Option<i64>>(1)?.map(|v| v.max(0) as u64),
                    has_error: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        out.extend(rows);
    }
    Ok(out)
}

fn email(conn: &Connection) -> CoreResult<EmailStatus> {
    let by = |s: &str| {
        count(
            conn,
            &format!("SELECT count(*) FROM email_outbox WHERE status = '{s}'"),
        )
    };
    let oldest: Option<i64> = conn.query_row(
        "SELECT min(created_at_ns) FROM email_outbox WHERE status = 'queued'",
        [],
        |r| r.get(0),
    )?;
    Ok(EmailStatus {
        queued: by("queued")?,
        sent: by("sent")?,
        failed: by("failed")?,
        oldest_queued_ns: oldest.map(|v| v.max(0) as u64),
    })
}

/// The owner and admins (organization managers) may read the metrics; so may a
/// canister controller, which the canister checks before calling with
/// `controller = true`.
pub fn may_read(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, root).map(|_| ())
}

/// The canister's health numbers. `runtime` is what the canister measured.
pub fn metrics(
    conn: &Connection,
    ctx: &Ctx,
    controller: bool,
    runtime: Runtime,
) -> CoreResult<Metrics> {
    if !controller {
        may_read(conn, ctx)?;
    }
    let day_ago = ctx.now_ns.saturating_sub(24 * 3_600 * 1_000_000_000) as i64;
    let denied: i64 = conn.query_row(
        "SELECT count(*) FROM audit_event WHERE outcome = 'denied' AND at_ns >= ?1",
        [day_ago],
        |r| r.get(0),
    )?;
    Ok(Metrics {
        runtime,
        invariants: invariants(conn)?,
        feeds: feeds(conn)?,
        email: email(conn)?,
        denied_last_day: denied.max(0) as u64,
        audit_events: crate::audit::count(conn)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, MANAGER, OWNER};

    #[test]
    fn invariants_hold_on_a_fresh_organization_and_count_every_table() {
        let s = sample();
        let inv = invariants(&s.conn).unwrap();
        assert!(inv.books_balance);
        assert!(inv.tables.iter().any(|t| t.table == "journal"));
        assert!(inv.tables.iter().any(|t| t.table == "node" && t.rows >= 6));
        assert_eq!(inv.schema as usize, crate::migrate::MIGRATIONS.len());
    }

    #[test]
    fn an_unbalanced_company_is_reported() {
        let s = sample();
        // Force one posted journal out of balance, the way a bug would.
        s.conn
            .execute_batch(&format!(
                "INSERT INTO journal (legal_entity_id, entry_date, period, memo, status,
                     total_cents, source, created_by, created_at_ns)
                 SELECT {e}, '2026-01-05', 202601, 'x', 'draft', 100, 'manual', 'x', 0;
                 INSERT INTO journal_line (journal_id, account_id, unit_id, debit_cents,
                     credit_cents, memo)
                 SELECT last_insert_rowid(), (SELECT id FROM account WHERE legal_entity_id = {e}
                     LIMIT 1), {e}, 100, 0, 'x';
                 UPDATE journal SET status = 'posted' WHERE id = (SELECT max(id) FROM journal);",
                e = s.company_a
            ))
            .unwrap();
        let inv = invariants(&s.conn).unwrap();
        assert!(!inv.books_balance);
        assert_eq!(
            inv.unbalanced,
            vec![Unbalanced {
                legal_entity_id: s.company_a,
                difference_cents: 100
            }]
        );
    }

    #[test]
    fn shrunk_names_tables_that_lost_rows() {
        let t = |n: &str, r: u64| TableRows {
            table: n.into(),
            rows: r,
        };
        let before = vec![t("a", 3), t("b", 2), t("gone", 1)];
        let after = vec![t("a", 3), t("b", 1), t("new", 5)];
        assert_eq!(shrunk(&before, &after), vec!["b", "gone"]);
    }

    #[test]
    fn only_owner_admin_or_controller_read_metrics() {
        let s = sample();
        let m = metrics(&s.conn, &ctx(OWNER), false, Runtime::default()).unwrap();
        assert!(m.invariants.books_balance);
        assert_eq!(m.email.queued, 0);
        assert!(matches!(
            metrics(&s.conn, &ctx(MANAGER), false, Runtime::default()),
            Err(CoreError::Denied(_))
        ));
        assert!(metrics(&s.conn, &ctx(MANAGER), true, Runtime::default()).is_ok());
    }
}
