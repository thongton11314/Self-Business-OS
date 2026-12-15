//! Admin-adjustable roles with protected defaults (#242, decision 0030).
//!
//! The eight built-in roles keep their defaults in code ([`Role::caps`]); this
//! module stores only what an admin or the owner changed, so with no changes every
//! role is exactly today's matrix. The rules:
//!
//! 1. Built-in roles are protected defaults, each with "Reset to default".
//! 2. Admins (and the owner) switch **everyday** permissions on or off for any role
//!    except Owner and Admin, and copy built-in roles into custom roles.
//! 3. Only the owner changes **owner-only** permissions (money and private ones).
//!    A change that gives one waits 24 hours, can be cancelled until then, and
//!    emails the owner.
//! 4. **Locked** for everyone: the Owner and Admin roles, owner-only powers, no
//!    approval permission for Staff (or a role copied from Staff), and approval
//!    amounts (they stay on the Limits screen). The locks are also applied when
//!    permissions are read, so a stored row can never get around them.
//! 5. Every change is audited with before and after, and shows in Home's
//!    security alert.

use crate::access::{self, cap, Cap, Role, HIGH_RISK_DELAY_NS};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Who may change a permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Admins and the owner; applies at once.
    Everyday,
    /// The owner only; giving one waits 24 hours.
    OwnerOnly,
    /// Nobody: always the default.
    Locked,
}

/// Everyday permissions (decision 0030 rule 2).
const EVERYDAY: &[&str] = &[
    "time.read",
    "time.manage",
    "time.approve",
    "reports.read",
    "sales.read",
    "sales.import",
    "customers.read",
    "customers.contact",
    "customers.manage",
    "people.read",
    "people.staffing",
    "files.share",
    "cash.operate",
];

/// Money and private permissions: the owner's to change (rule 3).
const OWNER_ONLY: &[&str] = &[
    "org.tax_id.read",
    "access.read",
    "access.grant",
    "audit.read",
    "ledger.read",
    "ledger.draft",
    "ledger.post",
    "ledger.approve",
    "period.close",
    "period.signoff",
    "bank.read",
    "bank.operate",
    "claims.review",
    "bills.approve",
    "cash.review",
    "people.personal.read",
    "people.manage",
    "integrations.manage",
    "sales.connect",
    "invoice.credit_approve",
    "time.approve_overtime",
    "payroll.read",
    "payroll.approve",
    "budget.draft",
    "budget.approve",
    "scenario.plan",
];

/// Approving or signing off. Staff never get these (rule 4).
const APPROVALS: &[&str] = &[
    "ledger.approve",
    "period.signoff",
    "period.reopen",
    "time.approve",
    "time.approve_overtime",
    "claims.review",
    "bills.approve",
    "invoice.credit_approve",
    "cash.review",
    "payroll.approve",
    "budget.approve",
];

/// Most custom roles an organization keeps (a cost limit, #200).
pub const MAX_CUSTOM_ROLES: i64 = 50;
/// Longest custom role name, in characters.
pub const MAX_NAME: usize = 40;

pub fn group(c: Cap) -> Group {
    if EVERYDAY.contains(&c.key) {
        Group::Everyday
    } else if OWNER_ONLY.contains(&c.key) {
        Group::OwnerOnly
    } else {
        Group::Locked
    }
}

pub fn is_approval(c: Cap) -> bool {
    APPROVALS.contains(&c.key)
}

fn find_cap(key: &str) -> CoreResult<Cap> {
    cap::ALL
        .iter()
        .copied()
        .find(|c| c.key == key)
        .ok_or_else(|| CoreError::Invalid(format!("there is no permission called {key}")))
}

/// A built-in role, or a custom role by id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleRef {
    BuiltIn(Role),
    Custom(i64),
}

/// The key role changes are stored under.
fn role_key(base: Role, custom: Option<i64>) -> String {
    match custom {
        Some(id) => format!("custom:{id}"),
        None => base.key().to_string(),
    }
}

/// Owner and Admin can't be changed, and no role is copied from them.
fn is_fixed(base: Role) -> bool {
    matches!(base, Role::Owner | Role::Admin)
}

/// The role's permissions at `now_ns`: its defaults, with changes in force, and the
/// locks applied again so no stored row can get around them.
pub fn effective_caps(
    conn: &Connection,
    base: Role,
    custom: Option<i64>,
    now_ns: u64,
) -> CoreResult<Vec<Cap>> {
    let defaults = base.caps();
    if is_fixed(base) {
        return Ok(defaults.to_vec());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT cap_key, allowed FROM role_change
         WHERE role_key = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns <= ?2
         ORDER BY effective_from_ns, id",
    )?;
    let changes = stmt
        .query_map(
            (role_key(base, custom), now_ns.min(i64::MAX as u64) as i64),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? == 1)),
        )?
        .collect::<Result<Vec<_>, _>>()?;
    if changes.is_empty() {
        return Ok(defaults.to_vec());
    }
    let mut on: Vec<bool> = cap::ALL
        .iter()
        .map(|c| defaults.iter().any(|d| d.key == c.key))
        .collect();
    for (key, allowed) in changes {
        if let Some(i) = cap::ALL.iter().position(|c| c.key == key) {
            on[i] = allowed;
        }
    }
    Ok(cap::ALL
        .iter()
        .zip(on)
        .filter(|(c, on)| {
            let default = defaults.iter().any(|d| d.key == c.key);
            match group(**c) {
                Group::Locked => default,
                _ if base == Role::Staff && is_approval(**c) => false,
                _ => *on,
            }
        })
        .map(|(c, _)| *c)
        .collect())
}

/// What the caller may change: everything changeable (owner), everyday only
/// (`org.manage` at the organization), or nothing.
fn editor(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    if crate::ops::is_owner(conn, ctx)? {
        return Ok(true);
    }
    let root = crate::org::root(conn)?
        .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, root)?;
    Ok(false)
}

struct Custom {
    name: String,
    base: Role,
}

fn load_custom(conn: &Connection, id: i64) -> CoreResult<Custom> {
    conn.query_row(
        "SELECT name, base_role FROM custom_role WHERE id = ?1 AND deleted_at_ns IS NULL",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )
    .optional()?
    .and_then(|(name, base)| Role::from_key(&base).map(|base| Custom { name, base }))
    .ok_or_else(|| CoreError::NotFound(format!("custom role {id}")))
}

/// A custom role's name, for emails.
pub fn custom_name(conn: &Connection, id: i64) -> CoreResult<String> {
    Ok(load_custom(conn, id)?.name)
}

/// A grant of custom role `id` must name the role it was copied from.
pub fn check_custom_grant(conn: &Connection, id: i64, role: Role) -> CoreResult<()> {
    let c = load_custom(conn, id)?;
    if c.base != role {
        return Err(CoreError::Invalid(format!(
            "{} is copied from the {} role",
            c.name,
            c.base.key()
        )));
    }
    Ok(())
}

fn resolve(conn: &Connection, role: RoleRef) -> CoreResult<(Role, Option<i64>, String)> {
    Ok(match role {
        RoleRef::BuiltIn(r) => (r, None, crate::invitations::role_label(r).to_string()),
        RoleRef::Custom(id) => {
            let c = load_custom(conn, id)?;
            (c.base, Some(id), c.name)
        }
    })
}

/// A change waiting to take effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: i64,
    pub role_key: String,
    pub cap_key: String,
    pub allowed: bool,
    pub effective_from_ns: u64,
    pub created_by: String,
}

/// The result of one change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: i64,
    /// When it takes effect: now, or 24 hours from now for an owner-only one.
    pub effective_from_ns: u64,
}

fn bit(c: Cap, on: bool) -> Vec<u8> {
    format!("{}={}", c.key, u8::from(on)).into_bytes()
}

/// Inserts one change and cancels anything still waiting for the same permission.
#[allow(clippy::too_many_arguments)]
fn record_change(
    conn: &Connection,
    ctx: &Ctx,
    base: Role,
    custom: Option<i64>,
    c: Cap,
    allowed: bool,
    by_owner: bool,
    label: &str,
) -> CoreResult<Change> {
    let key = role_key(base, custom);
    let now = effective_caps(conn, base, custom, ctx.now_ns)?
        .iter()
        .any(|x| x.key == c.key);
    let delayed = group(c) == Group::OwnerOnly && allowed && !now;
    let from = if delayed {
        ctx.now_ns.saturating_add(HIGH_RISK_DELAY_NS)
    } else {
        ctx.now_ns
    };
    conn.execute(
        "UPDATE role_change SET cancelled_at_ns = ?3, cancelled_by = ?4
         WHERE role_key = ?1 AND cap_key = ?2 AND cancelled_at_ns IS NULL
           AND effective_from_ns > ?3",
        (&key, c.key, ctx.now_ns as i64, &ctx.actor),
    )?;
    conn.execute(
        "INSERT INTO role_change
             (role_key, cap_key, allowed, effective_from_ns, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            &key,
            c.key,
            i64::from(allowed),
            from as i64,
            &ctx.actor,
            ctx.now_ns as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if delayed {
            "role.change.delayed"
        } else {
            "role.change"
        })
        .record(&format!("role:{key}"))
        .before(&bit(c, now))
        .after(&bit(c, allowed)),
    )?;
    if delayed || !by_owner || group(c) == Group::OwnerOnly {
        let word = if allowed { "can now" } else { "can no longer" };
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("{label} role changed"),
            &if delayed {
                format!(
                    "{} gave the {label} role the {} permission. It starts 24 hours after it \
                     was made. If you didn't expect this, cancel it in Admin, Roles before then.",
                    ctx.actor, c.key
                )
            } else {
                format!(
                    "{} changed the {label} role: it {word} use {}. If you didn't expect this, \
                     change it back in Admin, Roles.",
                    ctx.actor, c.key
                )
            },
        )?;
    }
    Ok(Change {
        id,
        effective_from_ns: from,
    })
}

/// Switches one permission on or off for a role (rules 2 to 4).
pub fn set_permission(
    conn: &Connection,
    ctx: &Ctx,
    role: RoleRef,
    cap_key: &str,
    allowed: bool,
) -> CoreResult<Change> {
    let by_owner = editor(conn, ctx)?;
    let (base, custom, label) = resolve(conn, role)?;
    let c = find_cap(cap_key)?;
    if is_fixed(base) {
        return Err(CoreError::Invalid(format!(
            "the {label} role can't be changed"
        )));
    }
    match group(c) {
        Group::Locked => {
            return Err(CoreError::Invalid(format!(
                "{} is locked: nobody can change it",
                c.key
            )))
        }
        Group::OwnerOnly if !by_owner => {
            return Err(CoreError::Denied(format!(
                "only the owner can change {}",
                c.key
            )))
        }
        _ => {}
    }
    if allowed && base == Role::Staff && is_approval(c) {
        return Err(CoreError::Invalid(format!(
            "staff roles can't approve: {} stays off",
            c.key
        )));
    }
    record_change(conn, ctx, base, custom, c, allowed, by_owner, &label)
}

/// Cancels an owner-only change still waiting its 24 hours. Owner only.
pub fn cancel_change(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    if !editor(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner can cancel a waiting change".into(),
        ));
    }
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT role_key, cap_key FROM role_change
             WHERE id = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns > ?2",
            (id, ctx.now_ns as i64),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (key, cap_key) = row.ok_or_else(|| CoreError::NotFound(format!("waiting change {id}")))?;
    conn.execute(
        "UPDATE role_change SET cancelled_at_ns = ?2, cancelled_by = ?3 WHERE id = ?1",
        (id, ctx.now_ns as i64, &ctx.actor),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("role.change.cancel")
            .record(&format!("role:{key}"))
            .before(cap_key.as_bytes()),
    )?;
    Ok(())
}

/// Puts a role back to its defaults and cancels its waiting changes. An admin
/// can't reset a role whose owner-only permissions differ from the defaults.
pub fn reset(conn: &Connection, ctx: &Ctx, role: RoleRef) -> CoreResult<u32> {
    let by_owner = editor(conn, ctx)?;
    let (base, custom, label) = resolve(conn, role)?;
    if is_fixed(base) {
        return Ok(0);
    }
    let key = role_key(base, custom);
    let now = effective_caps(conn, base, custom, ctx.now_ns)?;
    let has = |caps: &[Cap], c: Cap| caps.iter().any(|x| x.key == c.key);
    let diffs: Vec<Cap> = cap::ALL
        .iter()
        .copied()
        .filter(|c| has(&now, *c) != has(base.caps(), *c))
        .collect();
    let waiting = pending(conn, Some(&key), ctx.now_ns)?;
    if !by_owner
        && (diffs.iter().any(|c| group(*c) == Group::OwnerOnly)
            || waiting
                .iter()
                .any(|p| find_cap(&p.cap_key).map(group).ok() == Some(Group::OwnerOnly)))
    {
        return Err(CoreError::Denied(format!(
            "only the owner can reset the {label} role: it has owner-only changes"
        )));
    }
    conn.execute(
        "UPDATE role_change SET cancelled_at_ns = ?2, cancelled_by = ?3
         WHERE role_key = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns > ?2",
        (&key, ctx.now_ns as i64, &ctx.actor),
    )?;
    let mut n = 0;
    for c in diffs {
        record_change(
            conn,
            ctx,
            base,
            custom,
            c,
            has(base.caps(), c),
            by_owner,
            &label,
        )?;
        n += 1;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("role.reset").record(&format!("role:{key}")),
    )?;
    Ok(n)
}

/// Changes still waiting, for one role or all.
pub fn pending(conn: &Connection, key: Option<&str>, now_ns: u64) -> CoreResult<Vec<Pending>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, role_key, cap_key, allowed, effective_from_ns, created_by FROM role_change
         WHERE cancelled_at_ns IS NULL AND effective_from_ns > ?1
           AND (?2 IS NULL OR role_key = ?2)
         ORDER BY effective_from_ns, id",
    )?;
    let rows = stmt.query_map((now_ns as i64, key), |r| {
        Ok(Pending {
            id: r.get(0)?,
            role_key: r.get(1)?,
            cap_key: r.get(2)?,
            allowed: r.get::<_, i64>(3)? == 1,
            effective_from_ns: r.get::<_, i64>(4)? as u64,
            created_by: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Copies a built-in role (not Owner or Admin) into a new custom role.
pub fn create_custom(conn: &Connection, ctx: &Ctx, name: &str, base: Role) -> CoreResult<i64> {
    let by_owner = editor(conn, ctx)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(CoreError::Invalid(format!(
            "give the role a name of 1 to {MAX_NAME} characters"
        )));
    }
    if is_fixed(base) {
        return Err(CoreError::Invalid(
            "a role can't be copied from Owner or Global Admin".into(),
        ));
    }
    let lower = name.to_lowercase();
    let taken: i64 = conn.query_row(
        "SELECT COUNT(*) FROM custom_role WHERE deleted_at_ns IS NULL AND lower(name) = ?1",
        [&lower],
        |r| r.get(0),
    )?;
    if taken > 0
        || Role::ALL.iter().any(|r| {
            crate::invitations::role_label(*r).to_lowercase() == lower
                || r.key().replace('_', " ") == lower
        })
    {
        return Err(CoreError::Invalid(format!("a role called {name} exists")));
    }
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM custom_role WHERE deleted_at_ns IS NULL",
        [],
        |r| r.get(0),
    )?;
    if count >= MAX_CUSTOM_ROLES {
        return Err(CoreError::Invalid(format!(
            "an organization keeps at most {MAX_CUSTOM_ROLES} custom roles"
        )));
    }
    conn.execute(
        "INSERT INTO custom_role (name, base_role, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        (name, base.key(), &ctx.actor, ctx.now_ns as i64),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("role.create")
            .record(&format!("role:custom:{id}"))
            .after(format!("{name}|{}", base.key()).as_bytes()),
    )?;
    if !by_owner {
        crate::email::notify_owner(
            conn,
            ctx,
            "New role added",
            &format!(
                "{} added the role {name}, copied from {}. See it in Admin, Roles.",
                ctx.actor,
                crate::invitations::role_label(base)
            ),
        )?;
    }
    Ok(id)
}

/// Deletes a custom role nobody holds, now or later.
pub fn delete_custom(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    editor(conn, ctx)?;
    let c = load_custom(conn, id)?;
    let held: i64 = conn.query_row(
        "SELECT COUNT(*) FROM access_grant WHERE custom_role_id = ?1 AND revoked_at_ns IS NULL
           AND (valid_to_ns IS NULL OR valid_to_ns > ?2)",
        (id, ctx.now_ns as i64),
        |r| r.get(0),
    )?;
    if held > 0 {
        return Err(CoreError::Invalid(format!(
            "{} is still given to {held} people; remove their access first",
            c.name
        )));
    }
    let key = format!("custom:{id}");
    conn.execute(
        "UPDATE role_change SET cancelled_at_ns = ?2, cancelled_by = ?3
         WHERE role_key = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns > ?2",
        (&key, ctx.now_ns as i64, &ctx.actor),
    )?;
    conn.execute(
        "UPDATE custom_role SET deleted_at_ns = ?2, deleted_by = ?3 WHERE id = ?1",
        (id, ctx.now_ns as i64, &ctx.actor),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("role.delete")
            .record(&format!("role:{key}"))
            .before(c.name.as_bytes()),
    )?;
    Ok(())
}

/// One role on the Roles screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleView {
    pub role: RoleRef,
    pub base: Role,
    pub name: String,
    /// Owner and Admin: nothing can be changed.
    pub fixed: bool,
    /// Permission keys in force now.
    pub permissions: Vec<&'static str>,
    /// Permission keys it has by default (the built-in role's).
    pub defaults: Vec<&'static str>,
    pub pending: Vec<Pending>,
    /// People holding it now or later.
    pub people: u32,
}

/// One permission on the Roles screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionInfo {
    pub key: &'static str,
    pub group: Group,
    pub approval: bool,
}

pub fn permissions() -> Vec<PermissionInfo> {
    cap::ALL
        .iter()
        .map(|c| PermissionInfo {
            key: c.key,
            group: group(*c),
            approval: is_approval(*c),
        })
        .collect()
}

/// Every role with its permissions, for people who can see access at the
/// organization.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<RoleView>> {
    let root = crate::org::root(conn)?
        .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))?;
    access::authorize(conn, ctx, cap::ACCESS_READ, root)?;
    let mut refs: Vec<RoleRef> = Role::ALL.iter().map(|r| RoleRef::BuiltIn(*r)).collect();
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM custom_role WHERE deleted_at_ns IS NULL ORDER BY lower(name), id",
    )?;
    for id in stmt.query_map([], |r| r.get::<_, i64>(0))? {
        refs.push(RoleRef::Custom(id?));
    }
    let mut out = Vec::new();
    for role in refs {
        let (base, custom, name) = resolve(conn, role)?;
        let key = role_key(base, custom);
        let people: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT principal) FROM access_grant
             WHERE role = ?1 AND custom_role_id IS ?2 AND revoked_at_ns IS NULL
               AND (valid_to_ns IS NULL OR valid_to_ns > ?3)",
            (base.key(), custom, ctx.now_ns as i64),
            |r| r.get(0),
        )?;
        out.push(RoleView {
            role,
            base,
            name,
            fixed: is_fixed(base),
            permissions: effective_caps(conn, base, custom, ctx.now_ns)?
                .iter()
                .map(|c| c.key)
                .collect(),
            defaults: base.caps().iter().map(|c| c.key).collect(),
            pending: pending(conn, Some(&key), ctx.now_ns)?,
            people: people as u32,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{authorize, GrantInput, Mode};
    use crate::fixture::*;

    const HOUR: u64 = 3_600 * 1_000_000_000;

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.to_string(),
            now_ns,
        }
    }

    fn keys(conn: &Connection, r: Role, custom: Option<i64>, now: u64) -> Vec<&'static str> {
        effective_caps(conn, r, custom, now)
            .unwrap()
            .iter()
            .map(|c| c.key)
            .collect()
    }

    fn denied<T: std::fmt::Debug>(r: CoreResult<T>) -> bool {
        matches!(r, Err(CoreError::Denied(_)))
    }

    fn invalid<T: std::fmt::Debug>(r: CoreResult<T>) -> bool {
        matches!(r, Err(CoreError::Invalid(_)))
    }

    #[test]
    fn every_permission_is_sorted_into_one_group() {
        for c in cap::ALL {
            let n = [EVERYDAY.contains(&c.key), OWNER_ONLY.contains(&c.key)]
                .iter()
                .filter(|b| **b)
                .count();
            assert!(n <= 1, "{} is in two groups", c.key);
        }
        for k in EVERYDAY.iter().chain(OWNER_ONLY).chain(APPROVALS) {
            assert!(find_cap(k).is_ok(), "{k} is not a permission");
        }
        // Owner-only powers nobody else has by default stay locked.
        for k in [
            "limits.manage",
            "owner.alerts",
            "finance.plan",
            "period.reopen",
        ] {
            assert_eq!(group(find_cap(k).unwrap()), Group::Locked, "{k}");
        }
    }

    #[test]
    fn with_no_changes_every_role_is_its_default() {
        let s = sample();
        for r in Role::ALL {
            let want: Vec<&str> = r.caps().iter().map(|c| c.key).collect();
            let mut got = keys(&s.conn, r, None, NOW);
            let mut want = want;
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(got, want, "{}", r.key());
        }
    }

    #[test]
    fn an_admin_switches_off_timesheet_approval_for_location_managers() {
        let s = sample();
        assert!(authorize(&s.conn, &ctx(MANAGER), cap::TIME_APPROVE, s.location_1).is_ok());
        let ch = set_permission(
            &s.conn,
            &ctx(ADMIN),
            RoleRef::BuiltIn(Role::LocationManager),
            "time.approve",
            false,
        )
        .unwrap();
        assert_eq!(ch.effective_from_ns, NOW);
        assert!(denied(authorize(
            &s.conn,
            &ctx(MANAGER),
            cap::TIME_APPROVE,
            s.location_1
        )));
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'role.change'
                   AND record = 'role:location_manager'
                   AND before_digest IS NOT NULL AND after_digest IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    /// Every role, every permission, both directions, admin and owner: the outcome
    /// follows rules 2 to 4, and whatever was allowed is what the guard then sees.
    #[test]
    fn every_change_follows_the_rules() {
        let s = sample();
        let mut checked = 0;
        for r in Role::ALL {
            for c in cap::ALL {
                for (who, owner) in [(ADMIN, false), (OWNER, true)] {
                    for allowed in [true, false] {
                        let got =
                            set_permission(&s.conn, &ctx(who), RoleRef::BuiltIn(r), c.key, allowed);
                        let ok = !is_fixed(r)
                            && group(*c) != Group::Locked
                            && (owner || group(*c) == Group::Everyday)
                            && !(allowed && r == Role::Staff && is_approval(*c));
                        assert_eq!(
                            got.is_ok(),
                            ok,
                            "{who} {} {} {allowed}: {got:?}",
                            r.key(),
                            c.key
                        );
                        if ok {
                            let held = keys(&s.conn, r, None, LATER).contains(&c.key);
                            assert_eq!(held, allowed, "{} {}", r.key(), c.key);
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 8 * cap::ALL.len() * 4);
    }

    #[test]
    fn an_admin_cannot_touch_money_private_locked_or_fixed_permissions() {
        let s = sample();
        let a = ctx(ADMIN);
        let mgr = RoleRef::BuiltIn(Role::LocationManager);
        for k in OWNER_ONLY {
            assert!(denied(set_permission(&s.conn, &a, mgr, k, true)), "{k}");
        }
        assert!(invalid(set_permission(
            &s.conn,
            &a,
            mgr,
            "limits.manage",
            true
        )));
        assert!(invalid(set_permission(&s.conn, &a, mgr, "org.read", false)));
        for r in [Role::Owner, Role::Admin] {
            assert!(invalid(set_permission(
                &s.conn,
                &a,
                RoleRef::BuiltIn(r),
                "time.read",
                false
            )));
        }
        // People without org.manage at the organization can't change anything.
        for who in [MANAGER, ACCOUNTANT, HR, STAFF, CPA, STRANGER] {
            assert!(
                denied(set_permission(&s.conn, &ctx(who), mgr, "time.read", false)),
                "{who}"
            );
        }
        assert!(invalid(set_permission(&s.conn, &a, mgr, "no.such", true)));
    }

    #[test]
    fn an_owner_only_permission_waits_24_hours_and_emails_the_owner() {
        let s = sample();
        let o = ctx(OWNER);
        crate::email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let ch = set_permission(
            &s.conn,
            &o,
            RoleRef::BuiltIn(Role::Accountant),
            "cash.review",
            true,
        )
        .unwrap();
        assert_eq!(ch.effective_from_ns, NOW + HIGH_RISK_DELAY_NS);
        let acc = |t| authorize(&s.conn, &at(ACCOUNTANT, t), cap::CASH_REVIEW, s.company_a);
        assert!(denied(acc(NOW + 23 * HOUR)));
        assert!(acc(NOW + 24 * HOUR).is_ok());
        let delayed: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'role.change.delayed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(delayed, 1);
        let emails: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM email_outbox WHERE subject LIKE 'Accountant role changed%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(emails, 1);
        // Taking a permission away applies at once.
        let ch = set_permission(
            &s.conn,
            &o,
            RoleRef::BuiltIn(Role::Accountant),
            "ledger.post",
            false,
        )
        .unwrap();
        assert_eq!(ch.effective_from_ns, NOW);
    }

    #[test]
    fn a_waiting_change_can_be_cancelled_by_the_owner_only() {
        let s = sample();
        let ch = set_permission(
            &s.conn,
            &ctx(OWNER),
            RoleRef::BuiltIn(Role::Accountant),
            "cash.review",
            true,
        )
        .unwrap();
        assert!(denied(cancel_change(&s.conn, &ctx(ADMIN), ch.id)));
        assert_eq!(pending(&s.conn, None, NOW).unwrap().len(), 1);
        cancel_change(&s.conn, &ctx(OWNER), ch.id).unwrap();
        assert!(pending(&s.conn, None, NOW).unwrap().is_empty());
        assert!(!keys(&s.conn, Role::Accountant, None, LATER).contains(&"cash.review"));
        // Once in force it is no longer waiting.
        let ch = set_permission(
            &s.conn,
            &ctx(OWNER),
            RoleRef::BuiltIn(Role::Accountant),
            "cash.review",
            true,
        )
        .unwrap();
        assert!(matches!(
            cancel_change(&s.conn, &at(OWNER, NOW + 25 * HOUR), ch.id),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn staff_never_get_approvals_whoever_asks() {
        let s = sample();
        let id = create_custom(&s.conn, &ctx(ADMIN), "Shift lead", Role::Staff).unwrap();
        for role in [RoleRef::BuiltIn(Role::Staff), RoleRef::Custom(id)] {
            for k in APPROVALS {
                let c = find_cap(k).unwrap();
                if group(c) == Group::Locked {
                    continue;
                }
                assert!(
                    invalid(set_permission(&s.conn, &ctx(OWNER), role, k, true)),
                    "{k}"
                );
            }
        }
        // Even a stored row can't give it: the lock applies when reading too.
        s.conn
            .execute(
                "INSERT INTO role_change (role_key, cap_key, allowed, effective_from_ns,
                     created_by, created_at_ns) VALUES ('staff', 'bills.approve', 1, 0, 'x', 0)",
                [],
            )
            .unwrap();
        assert!(!keys(&s.conn, Role::Staff, None, NOW).contains(&"bills.approve"));
        s.conn
            .execute(
                "INSERT INTO role_change (role_key, cap_key, allowed, effective_from_ns,
                     created_by, created_at_ns) VALUES ('admin', 'ledger.post', 1, 0, 'x', 0),
                     ('hr_manager', 'limits.manage', 1, 0, 'x', 0)",
                [],
            )
            .unwrap();
        assert!(!keys(&s.conn, Role::Admin, None, NOW).contains(&"ledger.post"));
        assert!(!keys(&s.conn, Role::HrManager, None, NOW).contains(&"limits.manage"));
    }

    #[test]
    fn reset_puts_a_role_back_to_the_matrix() {
        let s = sample();
        let mgr = RoleRef::BuiltIn(Role::LocationManager);
        set_permission(&s.conn, &ctx(ADMIN), mgr, "time.approve", false).unwrap();
        set_permission(&s.conn, &ctx(ADMIN), mgr, "files.share", true).unwrap();
        set_permission(&s.conn, &ctx(OWNER), mgr, "ledger.read", true).unwrap();
        // An admin can't reset while an owner-only change is waiting.
        assert!(denied(reset(&s.conn, &ctx(ADMIN), mgr)));
        assert_eq!(reset(&s.conn, &ctx(OWNER), mgr).unwrap(), 2);
        let mut got = keys(&s.conn, Role::LocationManager, None, LATER);
        let mut want: Vec<&str> = Role::LocationManager.caps().iter().map(|c| c.key).collect();
        got.sort_unstable();
        want.sort_unstable();
        assert_eq!(got, want);
        assert!(pending(&s.conn, None, NOW).unwrap().is_empty());
    }

    #[test]
    fn a_custom_role_is_granted_and_guarded_like_a_built_in_one() {
        let s = sample();
        let id = create_custom(&s.conn, &ctx(ADMIN), "Shift lead", Role::Staff).unwrap();
        set_permission(
            &s.conn,
            &ctx(ADMIN),
            RoleRef::Custom(id),
            "cash.operate",
            true,
        )
        .unwrap();
        let input = GrantInput {
            principal: "shift-lead".into(),
            role: Role::Staff,
            node_id: s.location_1,
            mode: Mode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: Some(id),
        };
        // A location manager gives it, as they give Staff.
        access::grant(&s.conn, &ctx(MANAGER), &input).unwrap();
        let lead = ctx("shift-lead");
        assert!(authorize(&s.conn, &lead, cap::CASH_OPERATE, s.location_1).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &lead,
            cap::CASH_OPERATE,
            s.location_2
        )));
        // Plain staff are unchanged.
        assert!(denied(authorize(
            &s.conn,
            &ctx(STAFF),
            cap::CASH_OPERATE,
            s.location_1
        )));
        // The grant must name the role it was copied from.
        let wrong = GrantInput {
            principal: "someone".into(),
            role: Role::LocationManager,
            ..input.clone()
        };
        assert!(invalid(access::grant(&s.conn, &ctx(OWNER), &wrong)));
        // It can't be deleted while someone holds it.
        assert!(invalid(delete_custom(&s.conn, &ctx(ADMIN), id)));
        let view = list(&s.conn, &ctx(ADMIN)).unwrap();
        let lead_view = view.iter().find(|v| v.role == RoleRef::Custom(id)).unwrap();
        assert_eq!(lead_view.people, 1);
        assert!(lead_view.permissions.contains(&"cash.operate"));
        assert_eq!(view.len(), 9);
    }

    #[test]
    fn custom_roles_have_rules_of_their_own() {
        let s = sample();
        let a = ctx(ADMIN);
        assert!(invalid(create_custom(&s.conn, &a, "Boss", Role::Owner)));
        assert!(invalid(create_custom(&s.conn, &a, "Helper", Role::Admin)));
        assert!(invalid(create_custom(&s.conn, &a, "  ", Role::Staff)));
        // The built-in names, old and new, are taken (0055).
        for name in ["Admin", "global admin", "Owner"] {
            assert!(
                invalid(create_custom(&s.conn, &a, name, Role::Staff)),
                "{name}"
            );
        }
        assert!(invalid(create_custom(
            &s.conn,
            &a,
            &"x".repeat(41),
            Role::Staff
        )));
        assert!(invalid(create_custom(&s.conn, &a, "staff", Role::Staff)));
        assert!(denied(create_custom(
            &s.conn,
            &ctx(MANAGER),
            "Lead",
            Role::Staff
        )));
        let id = create_custom(&s.conn, &a, "Lead", Role::Staff).unwrap();
        assert!(invalid(create_custom(&s.conn, &a, "LEAD", Role::Staff)));
        delete_custom(&s.conn, &a, id).unwrap();
        assert!(matches!(
            set_permission(&s.conn, &a, RoleRef::Custom(id), "time.read", true),
            Err(CoreError::NotFound(_))
        ));
        for i in 0..MAX_CUSTOM_ROLES {
            create_custom(&s.conn, &a, &format!("Role {i}"), Role::Staff).unwrap();
        }
        assert!(invalid(create_custom(&s.conn, &a, "One more", Role::Staff)));
    }

    #[test]
    fn a_role_changed_to_post_to_the_books_waits_when_others_give_it() {
        let s = sample();
        set_permission(
            &s.conn,
            &ctx(OWNER),
            RoleRef::BuiltIn(Role::LocationManager),
            "ledger.post",
            true,
        )
        .unwrap();
        // The change is still waiting, but a grant made now outlives the wait.
        let g = access::grant(
            &s.conn,
            &ctx(ADMIN),
            &GrantInput {
                principal: "new-manager".into(),
                role: Role::LocationManager,
                node_id: s.location_2,
                mode: Mode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
                custom_role_id: None,
            },
        )
        .unwrap();
        let from: i64 = s
            .conn
            .query_row(
                "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
                [g],
                |r| r.get(0),
            )
            .unwrap();
        assert!(from as u64 >= NOW + HIGH_RISK_DELAY_NS);
    }

    #[test]
    fn the_security_alert_counts_role_changes() {
        let src = include_str!("home.rs");
        for a in [
            "role.change",
            "role.change.delayed",
            "role.change.cancel",
            "role.reset",
            "role.create",
            "role.delete",
        ] {
            assert!(src.contains(&format!("\"{a}\"")), "{a}");
        }
    }
}
