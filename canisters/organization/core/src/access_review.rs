//! The quarterly access review (#289; decision 0003 #10). Every 90 days the
//! owner sees every grant in force (who, which role, where, since when, who
//! gave it, when they last did anything) and keeps or removes each one.
//! Removing ends the grant like any other revoke. The owner gets an email and a
//! Home alert when a review is due.

use crate::access::{self, Role};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

/// Days between reviews.
pub const INTERVAL_NS: u64 = 90 * 24 * 60 * 60 * 1_000_000_000;
/// Past reviews shown.
const HISTORY: i64 = 8;

/// One finished review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub completed_at_ns: u64,
    pub completed_by: String,
    pub kept: u32,
    pub removed: u32,
}

/// One grant in force, as the owner reviews it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewGrant {
    pub grant_id: i64,
    pub principal: String,
    /// The person's name when the principal belongs to someone in the directory.
    pub person_name: Option<String>,
    pub role: Role,
    /// The role's name: a built-in label or the custom role's name.
    pub role_name: String,
    pub node_id: i64,
    pub node_name: String,
    pub mode: access::Mode,
    pub valid_from_ns: u64,
    pub valid_to_ns: Option<u64>,
    pub granted_by: String,
    /// The last audited action by this principal.
    pub last_active_ns: Option<u64>,
    /// False for the owner's own grants: nobody changes their own access.
    pub removable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// When the next review is due (it may be past).
    pub due_ns: u64,
    pub grants: Vec<ReviewGrant>,
    /// Newest first.
    pub history: Vec<Review>,
}

fn require_owner(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    if !crate::ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin reviews access".into(),
        ));
    }
    crate::org::root(conn)?
        .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))
}

/// When the next review is due: 90 days after the last one, or after the
/// organization's first owner grant. None before the organization exists.
pub fn due_ns(conn: &Connection) -> CoreResult<Option<u64>> {
    let last: Option<i64> =
        conn.query_row("SELECT MAX(completed_at_ns) FROM access_review", [], |r| {
            r.get(0)
        })?;
    let start = match last {
        Some(t) => Some(t),
        None => conn.query_row(
            "SELECT MIN(created_at_ns) FROM access_grant WHERE role = 'owner'",
            [],
            |r| r.get(0),
        )?,
    };
    Ok(start.map(|t| (t as u64).saturating_add(INTERVAL_NS)))
}

fn history(conn: &Connection) -> CoreResult<Vec<Review>> {
    let mut stmt = conn.prepare_cached(
        "SELECT completed_at_ns, completed_by, kept, removed FROM access_review
         ORDER BY completed_at_ns DESC, id DESC LIMIT ?1",
    )?;
    let out = stmt
        .query_map([HISTORY], |r| {
            Ok(Review {
                completed_at_ns: r.get::<_, i64>(0)? as u64,
                completed_by: r.get(1)?,
                kept: r.get::<_, i64>(2)? as u32,
                removed: r.get::<_, i64>(3)? as u32,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Every grant in force across the organization, for the owner.
pub fn page(conn: &Connection, ctx: &Ctx) -> CoreResult<Page> {
    let root = require_owner(conn, ctx)?;
    let grants = access::list_grants(conn, ctx, root)?;
    let mut out = Vec::with_capacity(grants.len());
    for g in grants {
        let person_name: Option<String> = conn
            .query_row(
                "SELECT display_name FROM person WHERE principal = ?1 LIMIT 1",
                [&g.principal],
                |r| r.get(0),
            )
            .optional()?;
        let node_name: String = conn
            .query_row("SELECT name FROM node WHERE id = ?1", [g.node_id], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_default();
        let granted_by: String = conn
            .query_row(
                "SELECT created_by FROM access_grant WHERE id = ?1",
                [g.id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_default();
        let last_active_ns: Option<i64> = conn.query_row(
            "SELECT MAX(at_ns) FROM audit_event WHERE actor = ?1",
            [&g.principal],
            |r| r.get(0),
        )?;
        let role_name = match g.custom_role_id {
            Some(id) => crate::roles::custom_name(conn, id)
                .unwrap_or_else(|_| crate::invitations::role_label(g.role).to_string()),
            None => crate::invitations::role_label(g.role).to_string(),
        };
        out.push(ReviewGrant {
            grant_id: g.id,
            removable: g.principal != ctx.actor,
            principal: g.principal,
            person_name,
            role: g.role,
            role_name,
            node_id: g.node_id,
            node_name,
            mode: g.mode,
            valid_from_ns: g.valid_from_ns,
            valid_to_ns: g.valid_to_ns,
            granted_by,
            last_active_ns: last_active_ns.map(|t| t as u64),
        });
    }
    Ok(Page {
        due_ns: due_ns(conn)?.unwrap_or(ctx.now_ns),
        grants: out,
        history: history(conn)?,
    })
}

/// Finishes a review: ends each grant in `remove` and keeps the rest. All or
/// nothing: one refused removal (the owner's own grant, the last owner) refuses
/// the whole review.
pub fn finish(conn: &Connection, ctx: &Ctx, remove: &[i64]) -> CoreResult<Review> {
    let root = require_owner(conn, ctx)?;
    if remove.len() > 10_000 {
        return Err(CoreError::Invalid("too many grants in one review".into()));
    }
    let mut ids = remove.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let in_force = access::list_grants(conn, ctx, root)?;
    for id in &ids {
        if !in_force.iter().any(|g| g.id == *id) {
            return Err(CoreError::NotFound(format!(
                "grant {id} isn't in force any more; open the review again"
            )));
        }
        access::revoke(conn, ctx, *id)?;
    }
    let removed = ids.len() as u32;
    let kept = (in_force.len() as u32).saturating_sub(removed);
    conn.execute(
        "INSERT INTO access_review (completed_at_ns, completed_by, kept, removed)
         VALUES (?1, ?2, ?3, ?4)",
        params![ctx.now_ns as i64, ctx.actor, kept, removed],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.review")
            .node(root)
            .after(format!("kept={kept};removed={removed}").as_bytes()),
    )?;
    Ok(Review {
        completed_at_ns: ctx.now_ns,
        completed_by: ctx.actor.clone(),
        kept,
        removed,
    })
}

/// Emails the owner once when a review falls due. For the hourly timer.
pub fn remind(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    let Some(due) = due_ns(conn)? else {
        return Ok(false);
    };
    if now_ns < due {
        return Ok(false);
    }
    let sent: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM access_review_reminder WHERE due_ns = ?1",
            [due as i64],
            |r| r.get(0),
        )
        .optional()?;
    if sent.is_some() {
        return Ok(false);
    }
    let ctx = Ctx::system(now_ns);
    crate::email::notify_owner(
        conn,
        &ctx,
        "Access review due",
        "It's time for the quarterly access review: check who can do what and remove \
         anything that's no longer needed. Open Admin, Access review.",
    )?;
    conn.execute(
        "INSERT INTO access_review_reminder (due_ns, sent_at_ns) VALUES (?1, ?2)",
        params![due as i64, now_ns as i64],
    )?;
    Ok(true)
}

/// Is a review due now, for Home's alert (`owner.alerts` holders).
pub fn is_due(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    Ok(due_ns(conn)?.is_some_and(|d| now_ns >= d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, ADMIN, HR, MANAGER, OWNER};

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }

    fn outbox(conn: &Connection) -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM email_outbox WHERE subject = 'Access review due'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn only_the_owner_reviews_and_removals_end_grants() {
        let s = sample();
        let now = 10_000_000_000_000;
        // A Global Admin reviews too (0088).
        assert!(page(&s.conn, &at(ADMIN, now)).is_ok());
        for who in [HR, MANAGER] {
            assert!(matches!(
                page(&s.conn, &at(who, now)),
                Err(CoreError::Denied(_))
            ));
            assert!(matches!(
                finish(&s.conn, &at(who, now), &[]),
                Err(CoreError::Denied(_))
            ));
        }
        let p = page(&s.conn, &at(OWNER, now)).unwrap();
        assert!(p.grants.len() >= 4);
        let own = p.grants.iter().find(|g| g.principal == OWNER).unwrap();
        assert!(!own.removable);
        let mgr = p.grants.iter().find(|g| g.principal == MANAGER).unwrap();
        assert!(mgr.removable);
        assert!(!mgr.role_name.is_empty() && !mgr.node_name.is_empty());

        // The owner's own grant can't be removed; nothing changes.
        assert!(finish(&s.conn, &at(OWNER, now), &[own.grant_id]).is_err());
        assert!(history(&s.conn).unwrap().is_empty());

        let r = finish(&s.conn, &at(OWNER, now), &[mgr.grant_id, mgr.grant_id]).unwrap();
        assert_eq!(r.removed, 1);
        assert_eq!(r.kept as usize, p.grants.len() - 1);
        assert!(access::active_grants(&s.conn, MANAGER, now + 1)
            .unwrap()
            .iter()
            .all(|g| g.id != mgr.grant_id));
        // A removed grant can't be removed again in a later review.
        assert!(matches!(
            finish(&s.conn, &at(OWNER, now + 2), &[mgr.grant_id]),
            Err(CoreError::NotFound(_))
        ));
        let p = page(&s.conn, &at(OWNER, now + 3)).unwrap();
        assert_eq!(p.history.len(), 1);
        assert_eq!(p.due_ns, now + INTERVAL_NS);
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'access.review'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    #[test]
    fn a_review_falls_due_every_90_days_and_reminds_once() {
        let s = sample();
        s.conn
            .execute(
                "INSERT INTO notify_setting (key, value) VALUES ('owner_email', 'owner@example.com')",
                [],
            )
            .unwrap();
        let due = due_ns(&s.conn).unwrap().unwrap();
        assert!(!is_due(&s.conn, due - 1).unwrap());
        assert!(!remind(&s.conn, due - 1).unwrap());
        assert!(is_due(&s.conn, due).unwrap());
        assert!(remind(&s.conn, due).unwrap());
        assert!(!remind(&s.conn, due + 1).unwrap(), "once per due date");
        assert_eq!(outbox(&s.conn), 1);
        finish(&s.conn, &at(OWNER, due + 5), &[]).unwrap();
        assert!(!is_due(&s.conn, due + 6).unwrap());
        assert_eq!(due_ns(&s.conn).unwrap(), Some(due + 5 + INTERVAL_NS));
        assert!(remind(&s.conn, due + 5 + INTERVAL_NS).unwrap());
        assert_eq!(outbox(&s.conn), 2);
    }
}
