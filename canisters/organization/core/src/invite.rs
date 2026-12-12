//! One-time owner invites: how the owner of a new organization signs in the first time.
//!
//! A canister controller creates an invite while the organization has no owner and
//! sends the owner the link. The owner's first sign-in redeems it: the caller
//! becomes the owner (`access::bootstrap_owner`), the invite is used up and both
//! steps are audited. Only the SHA-256 of the code is stored. Creating a new invite
//! cancels any earlier unused one, so at most one link works at a time.

use crate::access::{self, ANONYMOUS};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// How long an invite link works.
pub const INVITE_TTL_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

/// Length of the random code in bytes (shown as 64 hex characters).
pub const CODE_BYTES: usize = 32;

/// What `create` returns: the code to put in the link, and when it stops working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewInvite {
    pub code: String,
    pub expires_at_ns: u64,
}

fn has_owner(conn: &Connection) -> CoreResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM access_grant WHERE role = 'owner' AND revoked_at_ns IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn hash(code: &str) -> [u8; 32] {
    Sha256::digest(code.trim().to_ascii_lowercase().as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// True while an unused, unexpired invite exists (lets the cost filter drop
/// redemption calls when there is nothing to redeem).
pub fn is_open(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM owner_invite
         WHERE used_at_ns IS NULL AND cancelled_at_ns IS NULL AND expires_at_ns > ?1",
        [now_ns as i64],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Creates an owner invite from `random` (fresh randomness from the platform).
/// The canister allows this only for a controller. Refused once an owner exists.
pub fn create(conn: &Connection, ctx: &Ctx, random: [u8; CODE_BYTES]) -> CoreResult<NewInvite> {
    if has_owner(conn)? {
        return Err(CoreError::Invalid(
            "this organization already has an owner".into(),
        ));
    }
    let expires_at_ns = ctx
        .now_ns
        .checked_add(INVITE_TTL_NS)
        .filter(|t| *t <= i64::MAX as u64)
        .ok_or_else(|| CoreError::Invalid("time is out of range".into()))?;
    let cancelled = conn.execute(
        "UPDATE owner_invite SET cancelled_at_ns = ?1
         WHERE used_at_ns IS NULL AND cancelled_at_ns IS NULL",
        [ctx.now_ns as i64],
    )?;
    let code = hex(&random);
    conn.execute(
        "INSERT INTO owner_invite (code_sha256, created_by, created_at_ns, expires_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        (
            hash(&code).as_slice(),
            &ctx.actor,
            ctx.now_ns as i64,
            expires_at_ns as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.create_owner")
            .record(&format!("owner_invite:{id}"))
            .after(format!("expires:{expires_at_ns};cancelled_earlier:{cancelled}").as_bytes()),
    )?;
    Ok(NewInvite {
        code,
        expires_at_ns,
    })
}

/// Redeems an owner invite: the caller becomes the owner of a new organization
/// named `org_name`. Returns the organization's node id.
pub fn redeem(
    conn: &Connection,
    ctx: &Ctx,
    code: &str,
    org_name: &str,
    time_zone: &str,
) -> CoreResult<i64> {
    if ctx.actor.is_empty() || ctx.actor == ANONYMOUS {
        return Err(CoreError::Denied("sign in to accept the invite".into()));
    }
    // One message for every unusable code, so a guess learns nothing.
    let unusable = || CoreError::Invalid("this invite link is not valid or has expired".into());
    if code.trim().len() != CODE_BYTES * 2 {
        return Err(unusable());
    }
    let row: Option<(i64, i64, Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT id, expires_at_ns, used_at_ns, cancelled_at_ns
             FROM owner_invite WHERE code_sha256 = ?1",
            [hash(code).as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, expires, used, cancelled)) = row else {
        return Err(unusable());
    };
    if used.is_some() || cancelled.is_some() || expires as u64 <= ctx.now_ns {
        return Err(unusable());
    }
    let root = access::bootstrap_owner(conn, ctx, &ctx.actor, org_name, time_zone)?;
    conn.execute(
        "UPDATE owner_invite SET used_at_ns = ?1, used_by = ?2 WHERE id = ?3",
        (ctx.now_ns as i64, &ctx.actor, id),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.redeem_owner")
            .node(root)
            .record(&format!("owner_invite:{id}")),
    )?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Role;

    const OWNER: &str = "owner-principal";
    const OTHER: &str = "other-principal";

    fn ctx(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    fn new_invite(conn: &Connection, seed: u8, now: u64) -> String {
        create(conn, &ctx("controller", now), [seed; CODE_BYTES])
            .unwrap()
            .code
    }

    fn owner_roles(conn: &Connection, who: &str) -> Vec<Role> {
        access::active_grants(conn, who, u64::MAX / 4)
            .unwrap()
            .into_iter()
            .map(|g| g.role)
            .collect()
    }

    fn audit_actions(conn: &Connection) -> Vec<String> {
        let mut s = conn
            .prepare("SELECT action FROM audit_event ORDER BY id")
            .unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn first_sign_in_redeems_the_invite_and_becomes_owner() {
        let c = crate::test_db();
        let code = new_invite(&c, 7, 1_000);
        assert_eq!(code.len(), 64);
        assert!(is_open(&c, 1_000).unwrap());
        let root = redeem(
            &c,
            &ctx(OWNER, 2_000),
            &code,
            "Sample Org",
            "America/Chicago",
        )
        .unwrap();
        assert!(root > 0);
        assert_eq!(owner_roles(&c, OWNER), vec![Role::Owner, Role::Owner]);
        assert!(!is_open(&c, 2_000).unwrap(), "used up");
        let actions = audit_actions(&c);
        assert!(actions.contains(&"invite.create_owner".to_string()));
        assert_eq!(actions.last().unwrap(), "invite.redeem_owner");
        let used_by: String = c
            .query_row("SELECT used_by FROM owner_invite", [], |r| r.get(0))
            .unwrap();
        assert_eq!(used_by, OWNER);
    }

    #[test]
    fn a_used_invite_cannot_be_redeemed_again() {
        let c = crate::test_db();
        let code = new_invite(&c, 7, 1_000);
        redeem(&c, &ctx(OWNER, 2_000), &code, "Org", "America/Chicago").unwrap();
        let again = redeem(&c, &ctx(OTHER, 3_000), &code, "Org", "America/Chicago");
        assert!(matches!(again, Err(CoreError::Invalid(_))));
        assert!(owner_roles(&c, OTHER).is_empty());
    }

    #[test]
    fn expired_wrong_and_anonymous_are_refused() {
        let c = crate::test_db();
        let code = new_invite(&c, 7, 1_000);
        let late = 1_000 + INVITE_TTL_NS;
        assert!(matches!(
            redeem(&c, &ctx(OWNER, late), &code, "Org", "America/Chicago"),
            Err(CoreError::Invalid(_))
        ));
        let wrong = "0".repeat(64);
        assert!(matches!(
            redeem(&c, &ctx(OWNER, 2_000), &wrong, "Org", "America/Chicago"),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            redeem(&c, &ctx(OWNER, 2_000), "short", "Org", "America/Chicago"),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            redeem(&c, &ctx(ANONYMOUS, 2_000), &code, "Org", "America/Chicago"),
            Err(CoreError::Denied(_))
        ));
        // Codes are matched case-insensitively and trimmed (copied from an email).
        let root = redeem(
            &c,
            &ctx(OWNER, 2_000),
            &format!(" {} ", code.to_uppercase()),
            "Org",
            "America/Chicago",
        );
        assert!(root.is_ok());
    }

    #[test]
    fn a_new_invite_cancels_the_earlier_one() {
        let c = crate::test_db();
        let first = new_invite(&c, 1, 1_000);
        let second = new_invite(&c, 2, 1_500);
        assert!(redeem(&c, &ctx(OWNER, 2_000), &first, "Org", "America/Chicago").is_err());
        assert!(redeem(&c, &ctx(OWNER, 2_000), &second, "Org", "America/Chicago").is_ok());
    }

    #[test]
    fn no_invite_once_an_owner_exists() {
        let c = crate::test_db();
        access::bootstrap_owner(&c, &ctx("controller", 1), OWNER, "Org", "America/Chicago")
            .unwrap();
        assert!(matches!(
            create(&c, &ctx("controller", 2), [3; CODE_BYTES]),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn only_the_hash_is_stored() {
        let c = crate::test_db();
        let code = new_invite(&c, 9, 1_000);
        let stored: Vec<u8> = c
            .query_row("SELECT code_sha256 FROM owner_invite", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored.len(), 32);
        assert_ne!(hex(&stored), code);
    }
}
