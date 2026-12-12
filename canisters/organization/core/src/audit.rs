//! Append-only audit trail: every change and every denied action, with who, when
//! and what (decision 0002 #16, 0003 #4).
//!
//! Before and after values are stored only as SHA-256 digests, so the trail proves
//! what changed without holding personal data (review S15). The table rejects
//! UPDATE and DELETE with triggers, and no code path issues them.

use crate::{CoreResult, Ctx};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

/// Actor recorded for init, upgrades and timers.
pub const SYSTEM_ACTOR: &str = "system";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Denied,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Denied => "denied",
        }
    }
}

/// One audit event. Build with [`Event::ok`] or [`Event::denied`].
#[derive(Clone, Debug)]
pub struct Event<'a> {
    pub action: &'a str,
    pub outcome: Outcome,
    pub node_id: Option<i64>,
    pub record: Option<String>,
    pub before: Option<[u8; 32]>,
    pub after: Option<[u8; 32]>,
}

impl<'a> Event<'a> {
    pub fn ok(action: &'a str) -> Self {
        Self {
            action,
            outcome: Outcome::Ok,
            node_id: None,
            record: None,
            before: None,
            after: None,
        }
    }
    pub fn denied(action: &'a str) -> Self {
        Self {
            outcome: Outcome::Denied,
            ..Self::ok(action)
        }
    }
    pub fn node(mut self, node_id: i64) -> Self {
        self.node_id = Some(node_id);
        self
    }
    pub fn record(mut self, record: &str) -> Self {
        self.record = Some(record.to_string());
        self
    }
    /// Digest of the value before the change (canonical bytes from the module).
    pub fn before(mut self, value: &[u8]) -> Self {
        self.before = Some(digest(value));
        self
    }
    /// Digest of the value after the change.
    pub fn after(mut self, value: &[u8]) -> Self {
        self.after = Some(digest(value));
        self
    }
}

/// SHA-256 of a value's canonical bytes.
pub fn digest(value: &[u8]) -> [u8; 32] {
    Sha256::digest(value).into()
}

/// Writes one event. Call it inside the same transaction as the change.
pub fn record(conn: &Connection, ctx: &Ctx, ev: &Event<'_>) -> CoreResult<i64> {
    conn.execute(
        "INSERT INTO audit_event
             (at_ns, actor, node_id, action, record, before_digest, after_digest, outcome)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            ctx.now_ns as i64,
            &ctx.actor,
            ev.node_id,
            ev.action,
            ev.record.as_deref(),
            ev.before.as_ref().map(|d| &d[..]),
            ev.after.as_ref().map(|d| &d[..]),
            ev.outcome.as_str(),
        ),
    )?;
    Ok(conn.last_insert_rowid())
}

/// Number of audit events (for metrics and upgrade tests). Rows are never
/// deleted and ids are assigned in order, so the highest id is the count: one
/// index lookup instead of a scan of millions of rows.
pub fn count(conn: &Connection) -> CoreResult<u64> {
    let n: i64 = conn.query_row("SELECT COALESCE(MAX(id), 0) FROM audit_event", [], |r| {
        r.get(0)
    })?;
    Ok(n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_db, with_tx, CoreError};

    fn ctx() -> Ctx {
        Ctx {
            actor: "aaaaa-aa".into(),
            now_ns: 42,
        }
    }

    #[test]
    fn records_digests_not_values() {
        let c = test_db();
        let id = record(
            &c,
            &ctx(),
            &Event::ok("test.change")
                .node(7)
                .record("thing:1")
                .before(b"old")
                .after(b"new"),
        )
        .unwrap();
        let (actor, node, before, outcome): (String, i64, Vec<u8>, String) = c
            .query_row(
                "SELECT actor, node_id, before_digest, outcome FROM audit_event WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(actor, "aaaaa-aa");
        assert_eq!(node, 7);
        assert_eq!(before, digest(b"old").to_vec());
        assert_ne!(before, b"old".to_vec());
        assert_eq!(outcome, "ok");
    }

    #[test]
    fn rejects_update_and_delete() {
        let c = test_db();
        record(&c, &ctx(), &Event::denied("test.read")).unwrap();
        let before = count(&c).unwrap();
        assert!(c
            .execute("UPDATE audit_event SET actor = 'someone-else'", [])
            .is_err());
        assert!(c.execute("DELETE FROM audit_event", []).is_err());
        // REPLACE deletes the old row without firing DELETE triggers.
        assert!(c
            .execute(
                "INSERT OR REPLACE INTO audit_event (id, at_ns, actor, action, outcome)
                 VALUES (1, 0, 'someone-else', 'x', 'ok')",
                [],
            )
            .is_err());
        let actor: String = c
            .query_row("SELECT actor FROM audit_event WHERE id = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_ne!(actor, "someone-else");
        assert_eq!(count(&c).unwrap(), before);
    }

    #[test]
    fn change_and_audit_commit_together_or_not_at_all() {
        let mut c = test_db();
        let before = count(&c).unwrap();
        let r: Result<(), CoreError> = with_tx(&mut c, |tx| {
            record(tx, &ctx(), &Event::ok("test.change"))?;
            Err(CoreError::Invalid("rule broken".into()))
        });
        assert!(r.is_err());
        assert_eq!(count(&c).unwrap(), before, "rolled back with the change");
        with_tx(&mut c, |tx| {
            record(tx, &ctx(), &Event::ok("test.change"))?;
            Ok(())
        })
        .unwrap();
        assert_eq!(count(&c).unwrap(), before + 1);
    }
}
