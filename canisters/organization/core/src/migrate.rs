//! Numbered schema migrations, applied in `init` and `post_upgrade`.
//!
//! Rules: never edit or reorder a released migration; add a new one. Each must fit
//! well inside ICP's 300B-instruction upgrade limit, so large data rewrites run as
//! timer jobs instead. The whole upgrade is one message, so a failed migration traps
//! and ICP rolls the canister back to the old code and data.

use crate::{audit, CoreResult, Ctx};
use rusqlite::Connection;

/// Every migration, in order. The number is the schema version it produces.
pub const MIGRATIONS: &[(u32, &str)] = &[(1, include_str!("migrations/0001_audit.sql"))];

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
    let from = current(conn)?;
    if from > latest() {
        return Err(crate::CoreError::Invalid(format!(
            "database schema {from} is newer than this code ({}); refusing to downgrade",
            latest()
        )));
    }
    let mut applied = Vec::new();
    for (version, sql) in MIGRATIONS.iter().filter(|(v, _)| *v > from) {
        crate::with_tx(conn, |tx| {
            tx.execute_batch(sql)?;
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
        })?;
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

    #[test]
    fn a_failing_migration_leaves_nothing_behind() {
        let mut c = Connection::open_in_memory().unwrap();
        let r = crate::with_tx(&mut c, |tx| {
            tx.execute_batch("CREATE TABLE t (x INTEGER);")?;
            tx.execute_batch("THIS IS NOT SQL")?;
            Ok(())
        });
        assert!(r.is_err());
        let exists: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 't'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0);
    }
}
