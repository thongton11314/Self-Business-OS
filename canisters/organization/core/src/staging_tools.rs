//! Staging-only shortcuts (decision 0087), built only with the `staging-tools`
//! feature. Never in a release: `scripts/build-organization.sh` refuses the
//! feature unless `BOS_STAGING_TOOLS=1`, which only the manual "Staging: add
//! owner now" workflow sets, and the owner's production deploy checks its
//! module hashes against the release build, which has no features.
//!
//! The canister exposes these to controllers only. A controller can already
//! replace the canister's code, so this adds no power on staging; it only skips
//! the owner offers' codes, emails and waits (0042, 0050, 0051) for testing.

use crate::access::{self, Role};
use crate::audit;
use crate::handover::{is_owner, name_of, org_name, root};
use crate::{email, CoreError, CoreResult, Ctx};
use rusqlite::Connection;

pub mod assistant;

/// What the current owner becomes when someone else is made an owner now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Both stay owners: `to` becomes a co-owner.
    StayOwner,
    /// `from` stops being an owner and becomes a Global Admin.
    GlobalAdmin,
}

impl Then {
    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "owner" => Some(Then::StayOwner),
            "admin" => Some(Then::GlobalAdmin),
            _ => None,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Then::StayOwner => "owner",
            Then::GlobalAdmin => "admin",
        }
    }
}

/// The person the one open handover from `from` names, if there is one: lets
/// the workflow finish that handover without the new owner's full ID.
pub fn open_handover_target(conn: &Connection, from: &str) -> CoreResult<String> {
    let mut q = conn.prepare(
        "SELECT to_principal FROM ownership_handover
         WHERE status IN ('offered', 'accepted') AND from_principal = ?1",
    )?;
    let to: Vec<String> = q
        .query_map([from], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    match to.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(CoreError::Invalid(
            "no single open handover from that person; give the new owner's ID".into(),
        )),
    }
}

/// Makes `to`, who already holds access, an owner at once (what the co-owner
/// offer or handover does after its codes, emails and wait). With
/// `Then::GlobalAdmin`, `from` (an owner) leaves Owner and becomes a Global
/// Admin, as a handover with "Stay on as Global Admin" ends. Earlier roles of
/// whoever changes end (one role per person, 0048); every owner is emailed and
/// it is audited. An open handover from `from` to `to` that ends the same way is
/// finished now; any other open handover refuses it, as the app's offers do.
pub fn make_owner_now(
    conn: &Connection,
    ctx: &Ctx,
    from: &str,
    to: &str,
    then: Then,
) -> CoreResult<()> {
    let signed_in = |p: &str| !p.is_empty() && p != access::ANONYMOUS;
    if !signed_in(to) || !signed_in(from) {
        return Err(CoreError::Invalid("a signed-in person is required".into()));
    }
    if from == to {
        return Err(CoreError::Invalid("pick two different people".into()));
    }
    if !is_owner(conn, from, ctx.now_ns)? {
        return Err(CoreError::Invalid(format!(
            "{} is not an owner",
            name_of(conn, from)?
        )));
    }
    if is_owner(conn, to, ctx.now_ns)? {
        return Err(CoreError::Invalid(format!(
            "{} is already an owner",
            name_of(conn, to)?
        )));
    }
    if access::active_grants(conn, to, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Invalid(
            "the new owner must already have access; invite them first".into(),
        ));
    }
    // An open handover that already asks for this very change is finished now;
    // any other open handover must be cancelled first, as for the app's offers.
    let open: Vec<(i64, String, String, String)> = {
        let mut q = conn.prepare(
            "SELECT id, from_principal, to_principal, keep_as FROM ownership_handover
             WHERE status IN ('offered', 'accepted')",
        )?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let finishes = match open.as_slice() {
        [] => None,
        [(id, f, t, k)] if f == from && t == to && k == then.key() => Some(*id),
        _ => {
            return Err(CoreError::Invalid(
                "an ownership handover is open; cancel it in Admin, Owner first".into(),
            ))
        }
    };
    let root = root(conn)?;
    let now = ctx.now_ns as i64;
    let end_all = |who: &str| {
        conn.execute(
            "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3
             WHERE principal = ?1 AND revoked_at_ns IS NULL",
            (who, now, &ctx.actor),
        )
    };
    let add = |who: &str, role: Role| -> CoreResult<i64> {
        conn.execute(
            "INSERT INTO access_grant
                 (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns)
             VALUES (?1, ?2, ?3, 'operate', ?4, NULL, ?5, ?4)",
            (who, role.key(), root, now, &ctx.actor),
        )?;
        Ok(conn.last_insert_rowid())
    };
    end_all(to)?;
    let id = add(to, Role::Owner)?;
    if then == Then::GlobalAdmin {
        end_all(from)?;
        add(from, Role::Admin)?;
    }
    if let Some(h) = finishes {
        conn.execute(
            "UPDATE ownership_handover SET status = 'done', closed_at_ns = ?2, closed_by = ?3
             WHERE id = ?1",
            (h, now, &ctx.actor),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.owner.staging_make_owner")
            .node(root)
            .record(&format!("grant:{id}"))
            .after(format!("{from}|{to}|{}", then.key()).as_bytes()),
    )?;
    let org = org_name(conn)?;
    let (from_name, to_name) = (name_of(conn, from)?, name_of(conn, to)?);
    let rest = match then {
        Then::StayOwner => format!("{from_name} stays an owner too."),
        Then::GlobalAdmin => format!("{from_name} is now a Global Admin."),
    };
    email::notify_owner(
        conn,
        ctx,
        &format!("{to_name} is now an owner of {org} (staging)"),
        &format!(
            "{to_name} was made an owner of {org} at once with the staging-only tool \
             (decision 0087); {rest} This tool doesn't exist in production."
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, MANAGER, OWNER, STAFF};

    const T0: u64 = 1_825_848_000 * 1_000_000_000;

    fn ctx(now: u64) -> Ctx {
        Ctx {
            actor: "controller".into(),
            now_ns: now,
        }
    }

    fn roles(s: &crate::fixture::Sample, who: &str) -> Vec<Role> {
        access::active_grants(&s.conn, who, T0)
            .unwrap()
            .iter()
            .map(|g| g.role)
            .collect()
    }

    #[test]
    fn adds_a_co_owner_at_once() {
        let s = sample();
        make_owner_now(&s.conn, &ctx(T0), OWNER, MANAGER, Then::StayOwner).unwrap();
        assert_eq!(roles(&s, MANAGER), vec![Role::Owner], "earlier roles end");
        assert!(
            is_owner(&s.conn, OWNER, T0).unwrap(),
            "the owner stays owner"
        );
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action = 'org.owner.staging_make_owner'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    #[test]
    fn hands_over_and_the_old_owner_becomes_global_admin() {
        let s = sample();
        make_owner_now(&s.conn, &ctx(T0), OWNER, STAFF, Then::GlobalAdmin).unwrap();
        assert_eq!(roles(&s, STAFF), vec![Role::Owner]);
        assert_eq!(roles(&s, OWNER), vec![Role::Admin]);
        assert!(!is_owner(&s.conn, OWNER, T0).unwrap());
    }

    #[test]
    fn refuses_bad_people() {
        let s = sample();
        let c = ctx(T0);
        assert!(make_owner_now(&s.conn, &c, OWNER, OWNER, Then::StayOwner).is_err());
        assert!(make_owner_now(&s.conn, &c, MANAGER, STAFF, Then::StayOwner).is_err());
        assert!(make_owner_now(&s.conn, &c, OWNER, "nobody-here", Then::StayOwner).is_err());
        assert!(make_owner_now(&s.conn, &c, OWNER, access::ANONYMOUS, Then::StayOwner).is_err());
        assert!(make_owner_now(&s.conn, &c, OWNER, "", Then::GlobalAdmin).is_err());
        assert!(!is_owner(&s.conn, STAFF, T0).unwrap());
        assert!(is_owner(&s.conn, OWNER, T0).unwrap());
    }

    #[test]
    fn refuses_while_a_handover_is_open() {
        let s = sample();
        s.conn
            .execute(
                "INSERT INTO ownership_handover
                     (from_principal, to_principal, keep_as, status, started_at_ns, offer_ends_ns)
                 VALUES (?1, ?2, 'admin', 'offered', ?3, ?4)",
                (OWNER, STAFF, T0 as i64, (T0 + 1) as i64),
            )
            .unwrap();
        let e = make_owner_now(&s.conn, &ctx(T0), OWNER, MANAGER, Then::GlobalAdmin).unwrap_err();
        assert!(format!("{e:?}").contains("handover is open"));
        assert!(!is_owner(&s.conn, MANAGER, T0).unwrap());
        assert!(is_owner(&s.conn, OWNER, T0).unwrap());
    }

    #[test]
    fn finishes_an_open_handover_that_asks_for_the_same_change() {
        let s = sample();
        s.conn
            .execute(
                "INSERT INTO ownership_handover
                     (from_principal, to_principal, keep_as, status, started_at_ns, offer_ends_ns)
                 VALUES (?1, ?2, 'admin', 'offered', ?3, ?4)",
                (OWNER, STAFF, T0 as i64, (T0 + 1) as i64),
            )
            .unwrap();
        // A different ending is still refused.
        assert!(make_owner_now(&s.conn, &ctx(T0), OWNER, STAFF, Then::StayOwner).is_err());
        make_owner_now(&s.conn, &ctx(T0), OWNER, STAFF, Then::GlobalAdmin).unwrap();
        assert_eq!(roles(&s, STAFF), vec![Role::Owner]);
        assert_eq!(roles(&s, OWNER), vec![Role::Admin]);
        let status: String = s
            .conn
            .query_row("SELECT status FROM ownership_handover", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "done");
    }

    #[test]
    fn finds_the_open_handovers_person() {
        let s = sample();
        assert!(open_handover_target(&s.conn, OWNER).is_err());
        s.conn
            .execute(
                "INSERT INTO ownership_handover
                     (from_principal, to_principal, keep_as, status, started_at_ns, offer_ends_ns)
                 VALUES (?1, ?2, 'admin', 'offered', ?3, ?4)",
                (OWNER, STAFF, T0 as i64, (T0 + 1) as i64),
            )
            .unwrap();
        assert_eq!(open_handover_target(&s.conn, OWNER).unwrap(), STAFF);
        assert!(open_handover_target(&s.conn, STAFF).is_err());
    }

    #[test]
    fn then_keys() {
        assert_eq!(Then::from_key("owner"), Some(Then::StayOwner));
        assert_eq!(Then::from_key("admin"), Some(Then::GlobalAdmin));
        assert_eq!(Then::from_key("leave"), None);
    }
}
