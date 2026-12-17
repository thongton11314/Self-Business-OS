//! Numbered schema migrations, applied in `init` and `post_upgrade`.
//!
//! Rules: never edit or reorder a released migration; add a new one. Each must fit
//! well inside ICP's 300B-instruction upgrade limit, so large data rewrites run as
//! timer jobs instead. The whole upgrade is one message, so a failed migration traps
//! and ICP rolls the canister back to the old code and data.

use crate::{audit, CoreResult, Ctx};
use rusqlite::Connection;

// The list comes from the files in src/migrations (build.rs, #662): adding a
// migration is adding a file, nothing here changes. Versions 1 to 106 are the
// numbered files; newer ones are their UTC stamp, YYYYMMDDHHMM.
include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

/// Migrations that rebuild a table other tables point at. SQLite needs foreign
/// keys off for that, and the switch only works outside a transaction, so the
/// runner turns them off around these, checks every reference before commit and
/// always turns them back on.
const REBUILDS: &[u64] = &[71];

/// Data steps that need Rust, run right after a migration's SQL in the same
/// transaction.
fn after(tx: &Connection, ctx: &Ctx, version: u64) -> CoreResult<()> {
    if version == 4 {
        // Companies created before the ledger get the template chart.
        crate::ledger::seed_missing_charts(tx, ctx)?;
    }
    Ok(())
}

/// Schema level this code brings a database to: the number of migrations.
pub fn latest() -> u32 {
    MIGRATIONS.len() as u32
}

/// Schema level of the database: how many migrations it has applied (0 when
/// empty). Up to 106 this equals the newest version number, as before.
pub fn current(conn: &Connection) -> CoreResult<u32> {
    ensure_table(conn)?;
    let n: u32 = conn.query_row("SELECT COUNT(*) FROM schema_migration", [], |r| r.get(0))?;
    Ok(n)
}

fn ensure_table(conn: &Connection) -> CoreResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migration (
             version       INTEGER PRIMARY KEY,
             applied_at_ns INTEGER NOT NULL
         ) STRICT;",
    )?;
    Ok(())
}

/// Versions the database has applied, oldest first.
fn applied(conn: &Connection) -> CoreResult<Vec<u64>> {
    ensure_table(conn)?;
    let mut st = conn.prepare("SELECT version FROM schema_migration ORDER BY version")?;
    let rows = st.query_map([], |r| r.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for v in rows {
        out.push(v? as u64);
    }
    Ok(out)
}

/// Applies every migration newer than the database, each recorded and audited.
/// Returns the versions applied.
pub fn run(conn: &mut Connection, ctx: &Ctx) -> CoreResult<Vec<u64>> {
    run_list(conn, ctx, MIGRATIONS)
}

/// The runner, over any list (tests pass their own to exercise N to N+1 and
/// failures).
fn run_list(conn: &mut Connection, ctx: &Ctx, list: &[(u64, &str)]) -> CoreResult<Vec<u64>> {
    let done = applied(conn)?;
    // A version this code doesn't know means the database is from newer code.
    if let Some(v) = done.iter().find(|v| !list.iter().any(|(l, _)| l == *v)) {
        return Err(crate::CoreError::Invalid(format!(
            "database has schema version {v}, which this code doesn't know; refusing to downgrade"
        )));
    }
    let newest_done = done.last().copied().unwrap_or(0);
    let pending: Vec<&(u64, &str)> = list.iter().filter(|(v, _)| !done.contains(v)).collect();
    // Migrations apply in one fixed order everywhere: a missing one older than
    // what's applied would run out of order, so refuse (the Metadata check and
    // CI's upgrade test stop that before it merges).
    if let Some((v, _)) = pending.iter().find(|(v, _)| *v < newest_done) {
        return Err(crate::CoreError::Invalid(format!(
            "migration {v} is older than the applied {newest_done}; it must be restamped later"
        )));
    }
    let mut ran = Vec::new();
    for (version, sql) in pending {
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
                (*version as i64, ctx.now_ns as i64),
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
        ran.push(*version);
    }
    Ok(ran)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbered_then_stamped_and_increasing() {
        let numbered = MIGRATIONS.iter().filter(|(v, _)| *v < 10_000).count();
        for (i, (v, _)) in MIGRATIONS.iter().take(numbered).enumerate() {
            assert_eq!(*v as usize, i + 1, "the numbered migrations are 1, 2, 3...");
        }
        for pair in MIGRATIONS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "versions only go up");
        }
        for (v, _) in MIGRATIONS.iter().skip(numbered) {
            assert!(
                (202612170000..=999912312359).contains(v),
                "{v}: new migrations are YYYYMMDDHHMM stamps"
            );
        }
    }

    #[test]
    fn runs_every_migration_once() {
        let mut c = Connection::open_in_memory().unwrap();
        let ctx = Ctx::system(1);
        assert_eq!(
            run(&mut c, &ctx).unwrap(),
            MIGRATIONS.iter().map(|m| m.0).collect::<Vec<_>>()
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

    #[test]
    fn a_stamped_migration_applies_after_the_numbered_ones_and_once() {
        let mut c = Connection::open_in_memory().unwrap();
        run_list(&mut c, &Ctx::system(1), &MIGRATIONS[..2]).unwrap();
        let mut list = MIGRATIONS[..2].to_vec();
        list.push((202612171200, "CREATE TABLE stamped (x INTEGER);"));
        assert_eq!(
            run_list(&mut c, &Ctx::system(2), &list).unwrap(),
            vec![202612171200]
        );
        assert!(run_list(&mut c, &Ctx::system(3), &list).unwrap().is_empty());
        assert_eq!(current(&c).unwrap(), 3, "the level counts migrations");
    }

    #[test]
    fn a_migration_older_than_the_applied_ones_is_refused() {
        let mut c = Connection::open_in_memory().unwrap();
        let mut list = MIGRATIONS[..1].to_vec();
        list.push((202612171300, "CREATE TABLE later (x INTEGER);"));
        run_list(&mut c, &Ctx::system(1), &list).unwrap();
        // A parallel branch's older stamp arrives after the newer one shipped.
        list.insert(1, (202612171200, "CREATE TABLE earlier (x INTEGER);"));
        assert!(matches!(
            run_list(&mut c, &Ctx::system(2), &list),
            Err(crate::CoreError::Invalid(_))
        ));
        assert!(!table_exists(&c, "earlier"));
    }

    const V1: (u64, &str) = (1, "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT);");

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
        let upto: Vec<(u64, &str)> = before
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
