//! Several owners and admins (decisions 0050 and 0051).
//!
//! Admins sit above owners for access and setup (0051): they add co-owners
//! (through the handover, keep as Owner), remove owners and remove other
//! Admins. Owners run money, people and approvals. While the organization has
//! no Admin, owners act as Admins (`acts_as_admin`) so a business is never
//! stuck.
//!
//! - Removing an owner or an Admin needs an authenticator code and takes effect
//!   after 24 hours. Until then any other Admin (or acting Admin), or whoever
//!   started it, can cancel; the person being removed by someone else can't.
//!   Owners and Admins are emailed at each step.
//! - An owner steps down themselves the same way. The last owner is never
//!   removed, and the last Admin is never removed by someone else.
//! - An Admin steps down from Admin at once, as long as another Admin remains.
//!
//! Started Owner and Admin grants are never ended on the Access screen
//! (`access::revoke` refuses them), so this 24-hour path is the only way out.

use crate::access::{self, Mode, Role};
use crate::audit::{self, SYSTEM_ACTOR};
use crate::handover::{email_of, is_owner, name_of, org_name, require_code, root};
use crate::{email, email_confirm, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Wait before a removal or step-down takes effect.
pub const REMOVAL_WAIT_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

/// What a removed owner keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThenRole {
    /// Stays on as Admin.
    Admin,
    /// Leaves the organization.
    Leave,
}

impl ThenRole {
    fn key(self) -> &'static str {
        match self {
            ThenRole::Admin => "admin",
            ThenRole::Leave => "leave",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "admin" => Some(ThenRole::Admin),
            "leave" => Some(ThenRole::Leave),
            _ => None,
        }
    }
}

/// Which role a removal takes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovedRole {
    Owner,
    Admin,
}

impl RemovedRole {
    fn key(self) -> &'static str {
        match self {
            RemovedRole::Owner => "owner",
            RemovedRole::Admin => "admin",
        }
    }
    fn label(self) -> &'static str {
        match self {
            RemovedRole::Owner => "an owner",
            RemovedRole::Admin => "a Global Admin",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalStatus {
    Waiting,
    Done,
    Cancelled,
}

impl RemovalStatus {
    fn from_key(k: &str) -> Option<Self> {
        Some(match k {
            "waiting" => RemovalStatus::Waiting,
            "done" => RemovalStatus::Done,
            "cancelled" => RemovalStatus::Cancelled,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub id: i64,
    pub target: String,
    pub target_name: String,
    pub by: String,
    pub by_name: String,
    /// The role taken away.
    pub role: RemovedRole,
    pub then_role: ThenRole,
    pub status: RemovalStatus,
    pub started_at_ns: u64,
    pub effective_at_ns: u64,
    pub closed_at_ns: Option<u64>,
    /// When the owner being removed objected (decision 0094). It alerts
    /// everyone and doesn't stop the removal.
    pub objected_at_ns: Option<u64>,
}

/// An owner or admin as listed on Admin, Owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub principal: String,
    pub name: String,
    pub email_confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    pub owners: Vec<Member>,
    pub admins: Vec<Member>,
    /// Removals and step-downs waiting out their 24 hours.
    pub waiting: Vec<Removal>,
}

/// Everyone holding a started, permanent Owner grant at the root (operate).
pub fn owner_principals(conn: &Connection, now_ns: u64) -> CoreResult<Vec<String>> {
    let Some(root) = crate::org::root(conn)? else {
        return Ok(Vec::new());
    };
    let mut s = conn.prepare(
        "SELECT DISTINCT principal FROM access_grant
         WHERE role = 'owner' AND mode = 'operate' AND node_id = ?1
           AND revoked_at_ns IS NULL AND valid_from_ns <= ?2 AND valid_to_ns IS NULL
         ORDER BY principal",
    )?;
    let out = s
        .query_map((root, now_ns as i64), |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Everyone holding an Admin grant in force now, anywhere.
pub fn admin_principals(conn: &Connection, now_ns: u64) -> CoreResult<Vec<String>> {
    let mut s = conn.prepare(
        "SELECT DISTINCT principal FROM access_grant
         WHERE role = 'admin' AND revoked_at_ns IS NULL AND valid_from_ns <= ?1
           AND (valid_to_ns IS NULL OR valid_to_ns > ?1)
         ORDER BY principal",
    )?;
    let out = s
        .query_map([now_ns as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Does `who` act as an Admin: they hold Admin, or they own the organization
/// while it has no Admin (decision 0051)?
pub fn acts_as_admin(conn: &Connection, who: &str, now_ns: u64) -> CoreResult<bool> {
    let admins = admin_principals(conn, now_ns)?;
    if admins.iter().any(|a| a == who) {
        return Ok(true);
    }
    Ok(admins.is_empty() && is_owner(conn, who, now_ns)?)
}

/// Owners and Global Admins add and remove owners (decision 0094). Unlike
/// [`acts_as_admin`], an owner may while a Global Admin exists.
pub fn can_manage_owners(conn: &Connection, who: &str, now_ns: u64) -> CoreResult<bool> {
    Ok(is_owner(conn, who, now_ns)? || admin_principals(conn, now_ns)?.iter().any(|a| a == who))
}

const COLUMNS: &str = "id, target_principal, by_principal, then_role, status, started_at_ns, \
     effective_at_ns, closed_at_ns, role, objected_at_ns";

/// One `owner_removal` row as read, before names are looked up.
type RemovalRow = (
    i64,
    String,
    String,
    String,
    String,
    i64,
    i64,
    Option<i64>,
    String,
    Option<i64>,
);

fn load(conn: &Connection, filter: &str, arg: i64) -> CoreResult<Vec<Removal>> {
    let mut s = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM owner_removal WHERE {filter} ORDER BY id"
    ))?;
    let rows: Vec<RemovalRow> = s
        .query_map([arg], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, target, by, then, status, started, eff, closed, role, objected) in rows {
        out.push(Removal {
            id,
            target_name: name_of(conn, &target)?,
            by_name: name_of(conn, &by)?,
            target,
            by,
            role: if role == "admin" {
                RemovedRole::Admin
            } else {
                RemovedRole::Owner
            },
            then_role: ThenRole::from_key(&then)
                .ok_or_else(|| CoreError::Db("bad then_role".into()))?,
            status: RemovalStatus::from_key(&status)
                .ok_or_else(|| CoreError::Db("bad status".into()))?,
            started_at_ns: started as u64,
            effective_at_ns: eff as u64,
            closed_at_ns: closed.map(|v| v as u64),
            objected_at_ns: objected.map(|v| v as u64),
        });
    }
    Ok(out)
}

fn get(conn: &Connection, id: i64) -> CoreResult<Removal> {
    load(conn, "id = ?1", id)?
        .pop()
        .ok_or_else(|| CoreError::NotFound(format!("owner removal {id}")))
}

fn members(conn: &Connection, who: Vec<String>) -> CoreResult<Vec<Member>> {
    let mut out = Vec::with_capacity(who.len());
    for p in who {
        out.push(Member {
            name: name_of(conn, &p)?,
            email_confirmed: email_confirm::confirmed_email(conn, &p)?.is_some(),
            principal: p,
        });
    }
    out.sort_by_key(|m| m.name.to_lowercase());
    Ok(out)
}

/// The owners, admins and waiting removals. Owners and admins only.
pub fn overview(conn: &Connection, ctx: &Ctx) -> CoreResult<Overview> {
    let owners = owner_principals(conn, ctx.now_ns)?;
    let admins = admin_principals(conn, ctx.now_ns)?;
    if !owners.contains(&ctx.actor) && !admins.contains(&ctx.actor) {
        return Err(CoreError::Denied(
            "only owners and admins see who owns the organization".into(),
        ));
    }
    Ok(Overview {
        owners: members(conn, owners)?,
        admins: members(conn, admins)?,
        waiting: load(conn, "status = 'waiting' AND ?1 = ?1", 0)?,
    })
}

/// Emails every owner and Admin (confirmed email), the owner alert address and
/// the people in `also`, once each.
pub(crate) fn tell_owners(
    conn: &Connection,
    ctx: &Ctx,
    also: &[&str],
    subject: &str,
    text: &str,
) -> CoreResult<()> {
    let mut sent: Vec<String> = Vec::new();
    for who in also {
        if let Some(to) = email_of(conn, who)? {
            if !sent.contains(&to) {
                email::enqueue(conn, ctx, "owner_change", &to, subject, text, None)?;
                sent.push(to);
            }
        }
    }
    let mut everyone = owner_principals(conn, ctx.now_ns)?;
    everyone.extend(admin_principals(conn, ctx.now_ns)?);
    for who in everyone {
        if let Some(to) = email_confirm::confirmed_email(conn, &who)? {
            if !sent.contains(&to) {
                email::enqueue(conn, ctx, "owner_change", &to, subject, text, None)?;
                sent.push(to);
            }
        }
    }
    if let Some(alert) = email::owner_address(conn)? {
        if !sent.contains(&alert) {
            email::enqueue(conn, ctx, "owner_alert", &alert, subject, text, None)?;
        }
    }
    Ok(())
}

fn audit_step(conn: &Connection, ctx: &Ctx, action: &str, r: &Removal) -> CoreResult<()> {
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .record(&format!("owner_removal:{}", r.id))
            .after(
                format!(
                    "{}|{}|{}|{}",
                    r.target,
                    r.by,
                    r.role.key(),
                    r.then_role.key()
                )
                .as_bytes(),
            ),
    )?;
    Ok(())
}

/// Owners who would remain if `target` and everyone already waiting to be
/// removed left.
fn remaining(conn: &Connection, role: RemovedRole, target: &str, now_ns: u64) -> CoreResult<usize> {
    let leaving: Vec<String> = load(conn, "status = 'waiting' AND ?1 = ?1", 0)?
        .into_iter()
        .filter(|r| r.role == role)
        .map(|r| r.target)
        .collect();
    let holders = match role {
        RemovedRole::Owner => owner_principals(conn, now_ns)?,
        RemovedRole::Admin => admin_principals(conn, now_ns)?,
    };
    Ok(holders
        .into_iter()
        .filter(|p| p != target && !leaving.contains(p))
        .count())
}

/// An owner or Global Admin removes owner `target`, or an owner steps down,
/// after 24 hours (decisions 0050, 0094). Needs a freshly confirmed
/// authenticator code, and another owner must remain.
pub fn start_removal(
    conn: &Connection,
    ctx: &Ctx,
    target: &str,
    then: ThenRole,
) -> CoreResult<Removal> {
    let stepping_down = target == ctx.actor && is_owner(conn, &ctx.actor, ctx.now_ns)?;
    if !stepping_down && !can_manage_owners(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only an owner or a Global Admin removes an owner".into(),
        ));
    }
    require_code(conn, ctx)?;
    if !is_owner(conn, target, ctx.now_ns)? {
        return Err(CoreError::Invalid(format!(
            "{} isn't an owner",
            name_of(conn, target)?
        )));
    }
    start(conn, ctx, RemovedRole::Owner, target, then)
}

/// An Admin removes another Admin after 24 hours (decision 0051). Needs a
/// freshly confirmed authenticator code, and another Admin must remain. An
/// Admin leaving themselves uses `step_down_admin`.
pub fn start_admin_removal(conn: &Connection, ctx: &Ctx, target: &str) -> CoreResult<Removal> {
    if !acts_as_admin(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only a Global Admin removes a Global Admin".into(),
        ));
    }
    require_code(conn, ctx)?;
    if target == ctx.actor {
        return Err(CoreError::Invalid(
            "step down as Global Admin instead".into(),
        ));
    }
    if !admin_principals(conn, ctx.now_ns)?
        .iter()
        .any(|a| a == target)
    {
        return Err(CoreError::Invalid(format!(
            "{} isn't a Global Admin",
            name_of(conn, target)?
        )));
    }
    start(conn, ctx, RemovedRole::Admin, target, ThenRole::Leave)
}

fn start(
    conn: &Connection,
    ctx: &Ctx,
    role: RemovedRole,
    target: &str,
    then: ThenRole,
) -> CoreResult<Removal> {
    if !load(conn, "status = 'waiting' AND ?1 = ?1", 0)?
        .iter()
        .all(|r| r.target != target)
    {
        return Err(CoreError::Invalid(
            "a removal is already waiting for this person".into(),
        ));
    }
    if remaining(conn, role, target, ctx.now_ns)? == 0 {
        return Err(CoreError::Invalid(
            match role {
                RemovedRole::Owner => {
                    "the organization must keep an owner; add another owner first"
                }
                RemovedRole::Admin => "the organization must keep a Global Admin",
            }
            .into(),
        ));
    }
    let effective = ctx.now_ns.saturating_add(REMOVAL_WAIT_NS);
    conn.execute(
        "INSERT INTO owner_removal
             (target_principal, by_principal, then_role, status, started_at_ns, effective_at_ns, role)
         VALUES (?1, ?2, ?3, 'waiting', ?4, ?5, ?6)",
        (
            target,
            &ctx.actor,
            then.key(),
            ctx.now_ns as i64,
            effective as i64,
            role.key(),
        ),
    )?;
    let r = get(conn, conn.last_insert_rowid())?;
    audit_step(conn, ctx, "org.owner.remove.start", &r)?;
    let org = org_name(conn)?;
    let afterwards = match then {
        ThenRole::Admin => "stays on as Global Admin",
        ThenRole::Leave => "leaves the organization",
    };
    let what = role.label();
    let (subject, text) = if r.target == r.by {
        (
            format!("{} is stepping down as {what} of {org}", r.target_name),
            format!(
                "{} started stepping down as {what} of {org} on Business OS. In 24 hours they \
                 stop being {what} and {afterwards}. They, any owner or any Global Admin can \
                 cancel until then in Settings, Owners.",
                r.target_name
            ),
        )
    } else {
        (
            format!("{} is being removed as {what} of {org}", r.target_name),
            format!(
                "{} started removing {} as {what} of {org} on Business OS. In 24 hours {} stops \
                 being {what} and {afterwards}. {} Until then, anyone else who can remove {what} \
                 can cancel it in Settings, Owners. If you didn't expect this, cancel it now.",
                r.by_name,
                r.target_name,
                r.target_name,
                if role == RemovedRole::Owner {
                    "The person being removed can object there, which tells everyone."
                } else {
                    ""
                }
            ),
        )
    };
    tell_owners(conn, ctx, &[&r.target], &subject, &text)?;
    Ok(r)
}

/// Who may start or cancel a removal of `role` other than their own
/// step-down: owners and Global Admins for owners (0094), Global Admins for
/// Global Admins (0051, 0088).
fn may_remove(conn: &Connection, role: RemovedRole, who: &str, now_ns: u64) -> CoreResult<bool> {
    match role {
        RemovedRole::Owner => can_manage_owners(conn, who, now_ns),
        RemovedRole::Admin => acts_as_admin(conn, who, now_ns),
    }
}

/// Cancels a waiting removal. Anyone who may remove that role, except the
/// person being removed, can, and so can whoever started it (so an owner can
/// take back their own step-down).
pub fn cancel_removal(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Removal> {
    let r = get(conn, id)?;
    if r.by != ctx.actor && !may_remove(conn, r.role, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only an owner or a Global Admin cancels a removal".into(),
        ));
    }
    if r.target == ctx.actor && r.by != ctx.actor {
        return Err(CoreError::Denied(
            "another owner has to cancel your removal".into(),
        ));
    }
    if r.status != RemovalStatus::Waiting {
        return Err(CoreError::Invalid("this removal has already ended".into()));
    }
    close(conn, ctx, &r, "cancelled", &ctx.actor)?;
    let r = get(conn, id)?;
    audit_step(conn, ctx, "org.owner.remove.cancelled", &r)?;
    let org = org_name(conn)?;
    let by = name_of(conn, &ctx.actor)?;
    tell_owners(
        conn,
        ctx,
        &[&r.target],
        &format!("Removal at {org} cancelled"),
        &format!(
            "{by} cancelled the removal of {} as {} of {org}. Nothing has changed.",
            r.target_name,
            r.role.label()
        ),
    )?;
    Ok(r)
}

fn close(conn: &Connection, ctx: &Ctx, r: &Removal, status: &str, by: &str) -> CoreResult<()> {
    conn.execute(
        "UPDATE owner_removal SET status = ?2, closed_at_ns = ?3, closed_by = ?4 WHERE id = ?1",
        (r.id, status, ctx.now_ns as i64, by),
    )?;
    Ok(())
}

/// Hourly: removals past their 24 hours take effect, unless whoever started it
/// is no longer an owner or no other owner would remain. Returns how many took
/// effect.
pub fn run_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx {
        actor: SYSTEM_ACTOR.into(),
        now_ns,
    };
    let due = load(
        conn,
        "status = 'waiting' AND effective_at_ns <= ?1",
        now_ns as i64,
    )?;
    let mut done = 0;
    for r in due {
        let org = org_name(conn)?;
        let holders = match r.role {
            RemovedRole::Owner => owner_principals(conn, now_ns)?,
            RemovedRole::Admin => admin_principals(conn, now_ns)?,
        };
        let still_holds = holders.contains(&r.target);
        let others = holders.into_iter().filter(|p| *p != r.target).count();
        // Whoever started it must still have the right: an owner stepping down
        // is still an owner, anyone else still acts as an Admin.
        let starter_ok = if r.by == r.target {
            still_holds
        } else {
            may_remove(conn, r.role, &r.by, now_ns)?
        };
        if others == 0 || !starter_ok || !still_holds {
            close(conn, &ctx, &r, "cancelled", SYSTEM_ACTOR)?;
            audit_step(conn, &ctx, "org.owner.remove.cancelled", &r)?;
            tell_owners(
                conn,
                &ctx,
                &[&r.target],
                &format!("Removal at {org} cancelled"),
                &format!(
                    "The removal of {} as {} of {org} was cancelled: {}. Nothing has changed.",
                    r.target_name,
                    r.role.label(),
                    if others == 0 {
                        "nobody else would hold the role"
                    } else {
                        "whoever started it no longer has the right"
                    }
                ),
            )?;
            continue;
        }
        // Tell them before the grant ends, while they are still an owner.
        tell_owners(
            conn,
            &ctx,
            &[&r.target],
            &format!("{} is no longer {} of {org}", r.target_name, r.role.label()),
            &format!(
                "{} is no longer {} of {org}{}. Hosting control and the backup identity are \
                 separate and move only by the hosting runbook.",
                r.target_name,
                r.role.label(),
                match r.then_role {
                    ThenRole::Admin => " and stays on as Global Admin",
                    ThenRole::Leave => " and has left the organization",
                }
            ),
        )?;
        conn.execute(
            "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3
             WHERE principal = ?1 AND revoked_at_ns IS NULL",
            (&r.target, now_ns as i64, SYSTEM_ACTOR),
        )?;
        if r.role == RemovedRole::Owner && r.then_role == ThenRole::Admin {
            conn.execute(
                "INSERT INTO access_grant
                     (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?5)",
                (
                    &r.target,
                    Role::Admin.key(),
                    root(conn)?,
                    Mode::Operate.key(),
                    now_ns as i64,
                    &r.by,
                ),
            )?;
        }
        close(conn, &ctx, &r, "done", SYSTEM_ACTOR)?;
        let r = get(conn, r.id)?;
        audit_step(conn, &ctx, "org.owner.remove.done", &r)?;
        done += 1;
    }
    Ok(done)
}

/// An Admin gives up Admin at once (decision 0050), as long as another Admin
/// remains. Owners step down with `start_removal` instead. Returns how many
/// Admin grants ended.
pub fn step_down_admin(conn: &Connection, ctx: &Ctx) -> CoreResult<u32> {
    let mine: Vec<i64> = access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .into_iter()
        .filter(|g| g.role == Role::Admin)
        .map(|g| g.id)
        .collect();
    if mine.is_empty() {
        return Err(CoreError::Invalid("you aren't a Global Admin".into()));
    }
    let others = admin_principals(conn, ctx.now_ns)?
        .into_iter()
        .filter(|p| *p != ctx.actor)
        .count();
    if others == 0 {
        return Err(CoreError::Invalid(
            "the organization must keep a Global Admin; ask an owner to add another first".into(),
        ));
    }
    for id in &mine {
        conn.execute(
            "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3 WHERE id = ?1",
            (id, ctx.now_ns as i64, &ctx.actor),
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("access.admin.step_down").record(&format!("grant:{id}")),
        )?;
    }
    let org = org_name(conn)?;
    let name = name_of(conn, &ctx.actor)?;
    tell_owners(
        conn,
        ctx,
        &[],
        &format!("{name} stepped down as Global Admin of {org}"),
        &format!(
            "{name} gave up the Admin role at {org} on Business OS. They no longer have access. \
             If you didn't expect this, check Admin, Access."
        ),
    )?;
    Ok(mine.len() as u32)
}

/// The owner being removed objects (decision 0094): every owner and Global
/// Admin is emailed and the removal shows "objected". It still goes ahead
/// unless someone else cancels it. Only the person being removed, only for an
/// owner removal someone else started, and once.
pub fn object(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Removal> {
    let r = get(conn, id)?;
    if r.target != ctx.actor || r.by == ctx.actor || r.role != RemovedRole::Owner {
        return Err(CoreError::Denied(
            "only the owner being removed can object".into(),
        ));
    }
    if r.status != RemovalStatus::Waiting {
        return Err(CoreError::Invalid("this removal has already ended".into()));
    }
    if r.objected_at_ns.is_some() {
        return Err(CoreError::Invalid("you already objected".into()));
    }
    conn.execute(
        "UPDATE owner_removal SET objected_at_ns = ?2 WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    let r = get(conn, id)?;
    audit_step(conn, ctx, "org.owner.remove.object", &r)?;
    let org = org_name(conn)?;
    tell_owners(
        conn,
        ctx,
        &[&r.by],
        &format!(
            "{} objects to being removed as an owner of {org}",
            r.target_name
        ),
        &format!(
            "{} objected to {}'s removal of them as an owner of {org}. It still takes effect \
             when the 24 hours end unless another owner or Global Admin cancels it in Settings, \
             Owners.",
            r.target_name, r.by_name
        ),
    )?;
    Ok(r)
}

/// The waiting removal for `target`, if any.
pub fn waiting_for(conn: &Connection, target: &str) -> CoreResult<Option<Removal>> {
    conn.query_row(
        "SELECT id FROM owner_removal WHERE status = 'waiting' AND target_principal = ?1",
        [target],
        |r| r.get::<_, i64>(0),
    )
    .optional()?
    .map(|id| get(conn, id))
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, Sample, ACCOUNTANT, ADMIN, MANAGER, OWNER, STAFF};
    use crate::handover::{self, KeepAs};
    use crate::mfa;

    const HOUR: u64 = 60 * 60 * 1_000_000_000;
    const T0: u64 = 1_825_848_000 * 1_000_000_000;
    const CO: &str = "co-owner-principal";

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }

    fn confirmed(s: &Sample, who: &str, now: u64) {
        let secret = [7u8; mfa::SECRET_LEN];
        let code = |t: u64| format!("{:06}", mfa::hotp(&secret, t / 1_000_000_000 / 30));
        if !mfa::status(&s.conn, &at(who, now)).unwrap().enrolled {
            mfa::enroll(&s.conn, &at(who, now), &secret, &code(now)).unwrap();
        }
        let later = now + 31 * 1_000_000_000;
        assert!(mfa::confirm(&s.conn, &at(who, later), &code(later)).unwrap());
    }

    /// The Admin adds MANAGER as an owner (0094), returning the time after.
    fn co_owner(s: &Sample) -> u64 {
        for (who, addr) in [
            (OWNER, "owner@example.com"),
            (ADMIN, "admin@example.com"),
            (MANAGER, "manager@example.com"),
        ] {
            email_confirm::confirm_for_test(&s.conn, who, addr);
        }
        confirmed(s, ADMIN, T0);
        let t1 = T0 + 60_000_000_000;
        confirmed(s, OWNER, T0);
        let h = handover::start(&s.conn, &at(ADMIN, t1), MANAGER, KeepAs::Owner).unwrap();
        assert!(
            !is_owner(&s.conn, MANAGER, t1).unwrap(),
            "not before accepting"
        );
        confirmed(s, MANAGER, t1);
        let t2 = t1 + 60_000_000_000;
        let h = handover::accept(&s.conn, &at(MANAGER, t2), h.id).unwrap();
        // An owner as soon as they accept (0094).
        assert_eq!(h.status, handover::Status::Done);
        assert!(is_owner(&s.conn, MANAGER, t2).unwrap());
        assert_eq!(handover::run_due(&s.conn, t2 + HOUR).unwrap(), 0);
        t2
    }

    /// Adds a second Admin directly, as the fixture does.
    fn second_admin(s: &Sample) {
        s.conn
            .execute(
                "INSERT INTO access_grant
                     (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns)
                 VALUES (?1, 'admin', ?2, 'operate', 0, NULL, ?3, 0)",
                (CO, s.root, ADMIN),
            )
            .unwrap();
    }

    #[test]
    fn a_new_owner_joins_on_accepting_and_both_stay_owners() {
        let s = sample();
        let t = co_owner(&s);
        assert_eq!(
            owner_principals(&s.conn, t).unwrap(),
            vec![MANAGER.to_string(), OWNER.to_string()]
        );
        // One role per person: the co-owner's location manager role ended.
        let roles: Vec<Role> = access::active_grants(&s.conn, MANAGER, t)
            .unwrap()
            .into_iter()
            .map(|g| g.role)
            .collect();
        assert_eq!(roles, vec![Role::Owner]);
        // The Admin keeps their role.
        assert!(acts_as_admin(&s.conn, ADMIN, t).unwrap());
        // An owner can't be offered ownership again.
        confirmed(&s, ADMIN, t);
        assert!(matches!(
            handover::start(
                &s.conn,
                &at(ADMIN, t + 60_000_000_000),
                MANAGER,
                KeepAs::Owner
            ),
            Err(CoreError::Invalid(_))
        ));
        let o = overview(&s.conn, &at(ADMIN, t)).unwrap();
        assert_eq!(o.owners.len(), 2);
        assert!(overview(&s.conn, &at(STAFF, t)).is_err());
    }

    #[test]
    fn owners_act_as_admins_only_while_there_is_no_admin() {
        let s = sample();
        assert!(!acts_as_admin(&s.conn, OWNER, T0).unwrap());
        assert!(acts_as_admin(&s.conn, ADMIN, T0).unwrap());
        s.conn
            .execute(
                "UPDATE access_grant SET revoked_at_ns = 1 WHERE role = 'admin'",
                [],
            )
            .unwrap();
        assert!(acts_as_admin(&s.conn, OWNER, T0).unwrap());
        assert!(!acts_as_admin(&s.conn, STAFF, T0).unwrap());
    }

    #[test]
    fn any_admin_cancels_a_handover() {
        let s = sample();
        let t = co_owner(&s);
        confirmed(&s, OWNER, t);
        let h = handover::start_legacy(
            &s.conn,
            &at(OWNER, t + 60_000_000_000),
            MANAGER,
            KeepAs::Leave,
        );
        assert!(h.is_err(), "MANAGER is already an owner");
        email_confirm::confirm_for_test(&s.conn, STAFF, "staff@example.com");
        // A full handover opened before 0094 can still be cancelled.
        let h = handover::start_legacy(
            &s.conn,
            &at(OWNER, t + 60_000_000_000),
            STAFF,
            KeepAs::Leave,
        )
        .unwrap();
        assert!(handover::cancel(&s.conn, &at(ACCOUNTANT, t + HOUR), h.id).is_err());
        let c = handover::cancel(&s.conn, &at(ADMIN, t + HOUR), h.id).unwrap();
        assert_eq!(c.status, handover::Status::Cancelled);
    }

    #[test]
    fn an_admin_removes_an_owner_after_24_hours_and_the_owner_cant_cancel() {
        let s = sample();
        let t = co_owner(&s);
        confirmed(&s, ADMIN, t);
        let t1 = t + 60_000_000_000;
        let r = start_removal(&s.conn, &at(ADMIN, t1), MANAGER, ThenRole::Leave).unwrap();
        assert_eq!(r.role, RemovedRole::Owner);
        assert_eq!(r.effective_at_ns, t1 + REMOVAL_WAIT_NS);
        assert!(matches!(
            cancel_removal(&s.conn, &at(MANAGER, t1 + HOUR), r.id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            cancel_removal(&s.conn, &at(ACCOUNTANT, t1 + HOUR), r.id),
            Err(CoreError::Denied(_))
        ));
        assert_eq!(run_due(&s.conn, t1 + 23 * HOUR).unwrap(), 0);
        assert!(is_owner(&s.conn, MANAGER, t1 + 23 * HOUR).unwrap());
        let t2 = t1 + REMOVAL_WAIT_NS;
        assert_eq!(run_due(&s.conn, t2).unwrap(), 1);
        assert!(access::active_grants(&s.conn, MANAGER, t2)
            .unwrap()
            .is_empty());
        assert_eq!(
            owner_principals(&s.conn, t2).unwrap(),
            vec![OWNER.to_string()]
        );
        let steps: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action LIKE 'org.owner.remove.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(steps, 2, "start, done");
        let to_manager: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM email_outbox WHERE to_addr = 'manager@example.com'
                   AND kind = 'owner_change'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            to_manager, 2,
            "the removed owner hears at the start and the end"
        );
    }

    #[test]
    fn another_admin_or_the_starter_cancels_a_removal() {
        let s = sample();
        let t = co_owner(&s);
        second_admin(&s);
        confirmed(&s, ADMIN, t);
        let r = start_removal(
            &s.conn,
            &at(ADMIN, t + 60_000_000_000),
            MANAGER,
            ThenRole::Leave,
        )
        .unwrap();
        let c = cancel_removal(&s.conn, &at(CO, t + HOUR), r.id).unwrap();
        assert_eq!(c.status, RemovalStatus::Cancelled);
        assert_eq!(run_due(&s.conn, t + 2 * REMOVAL_WAIT_NS).unwrap(), 0);
        assert!(is_owner(&s.conn, MANAGER, t + 2 * REMOVAL_WAIT_NS).unwrap());
    }

    #[test]
    fn an_owner_steps_down_but_never_the_last() {
        let s = sample();
        // Alone, the owner can't step down.
        let early = T0 - 2 * HOUR;
        confirmed(&s, OWNER, early);
        assert!(matches!(
            start_removal(
                &s.conn,
                &at(OWNER, early + 60_000_000_000),
                OWNER,
                ThenRole::Admin
            ),
            Err(CoreError::Invalid(_))
        ));
        let t = co_owner(&s);
        confirmed(&s, MANAGER, t);
        let t1 = t + 60_000_000_000;
        let r = start_removal(&s.conn, &at(MANAGER, t1), MANAGER, ThenRole::Admin).unwrap();
        // With one already leaving, the other can't also leave.
        confirmed(&s, OWNER, t1);
        assert!(matches!(
            start_removal(
                &s.conn,
                &at(OWNER, t1 + 60_000_000_000),
                OWNER,
                ThenRole::Leave
            ),
            Err(CoreError::Invalid(_))
        ));
        let t2 = t1 + REMOVAL_WAIT_NS;
        assert_eq!(run_due(&s.conn, t2).unwrap(), 1);
        assert_eq!(r.target, MANAGER);
        let roles: Vec<Role> = access::active_grants(&s.conn, MANAGER, t2)
            .unwrap()
            .into_iter()
            .map(|g| g.role)
            .collect();
        assert_eq!(roles, vec![Role::Admin], "stays on as Admin");
        assert_eq!(
            owner_principals(&s.conn, t2).unwrap(),
            vec![OWNER.to_string()]
        );
    }

    #[test]
    fn removal_needs_a_code_and_an_admin() {
        let s = sample();
        let t = co_owner(&s);
        let late = t + HOUR;
        assert!(matches!(
            start_removal(&s.conn, &at(ADMIN, late), MANAGER, ThenRole::Leave),
            Err(CoreError::Denied(_))
        ));
        confirmed(&s, ACCOUNTANT, late);
        assert!(matches!(
            start_removal(
                &s.conn,
                &at(ACCOUNTANT, late + 60_000_000_000),
                MANAGER,
                ThenRole::Leave
            ),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn owner_and_admin_grants_never_end_on_the_access_screen() {
        let s = sample();
        let t = co_owner(&s);
        let g = access::active_grants(&s.conn, MANAGER, t).unwrap()[0].id;
        assert!(access::revoke(&s.conn, &at(ADMIN, t), g).is_err());
        assert!(is_owner(&s.conn, MANAGER, t).unwrap());
        second_admin(&s);
        let a = access::active_grants(&s.conn, CO, t).unwrap()[0].id;
        assert!(access::revoke(&s.conn, &at(ADMIN, t), a).is_err());
    }

    #[test]
    fn an_admin_removes_another_admin_after_24_hours_but_never_the_last() {
        let s = sample();
        confirmed(&s, ADMIN, T0);
        let t = T0 + 60_000_000_000;
        // ADMIN is the only Admin: CO isn't one, and ADMIN can't remove themselves.
        assert!(start_admin_removal(&s.conn, &at(ADMIN, t), CO).is_err());
        assert!(start_admin_removal(&s.conn, &at(ADMIN, t), ADMIN).is_err());
        second_admin(&s);
        // Owners don't remove Admins while an Admin exists.
        confirmed(&s, OWNER, T0);
        assert!(matches!(
            start_admin_removal(&s.conn, &at(OWNER, t), CO),
            Err(CoreError::Denied(_))
        ));
        let r = start_admin_removal(&s.conn, &at(ADMIN, t), CO).unwrap();
        assert_eq!(r.role, RemovedRole::Admin);
        // CO can't cancel their own removal.
        assert!(cancel_removal(&s.conn, &at(CO, t + HOUR), r.id).is_err());
        let t2 = t + REMOVAL_WAIT_NS;
        assert_eq!(run_due(&s.conn, t2).unwrap(), 1);
        assert_eq!(
            admin_principals(&s.conn, t2).unwrap(),
            vec![ADMIN.to_string()]
        );
        assert!(access::active_grants(&s.conn, CO, t2).unwrap().is_empty());
        // A step-down already waiting counts: the last Admin stays.
        assert!(waiting_for(&s.conn, CO).unwrap().is_none());
    }

    #[test]
    fn an_admin_steps_down_only_if_another_admin_remains() {
        let s = sample();
        assert!(matches!(
            step_down_admin(&s.conn, &at(ADMIN, T0)),
            Err(CoreError::Invalid(_))
        ));
        second_admin(&s);
        assert_eq!(step_down_admin(&s.conn, &at(ADMIN, T0)).unwrap(), 1);
        assert!(access::active_grants(&s.conn, ADMIN, T0)
            .unwrap()
            .is_empty());
        // The one left can't.
        assert!(step_down_admin(&s.conn, &at(CO, T0)).is_err());
        assert!(step_down_admin(&s.conn, &at(STAFF, T0)).is_err());
        assert!(waiting_for(&s.conn, OWNER).unwrap().is_none());
    }

    /// 0094: an owner adds an owner while a Global Admin exists, and the
    /// Global Admin role of someone made owner stays.
    #[test]
    fn an_owner_adds_an_owner_and_a_global_admin_keeps_that_role() {
        let s = sample();
        for (who, addr) in [(OWNER, "owner@example.com"), (ADMIN, "admin@example.com")] {
            email_confirm::confirm_for_test(&s.conn, who, addr);
        }
        confirmed(&s, OWNER, T0);
        let t1 = T0 + 60_000_000_000;
        // Staff can't offer ownership.
        confirmed(&s, STAFF, T0);
        assert!(matches!(
            handover::start(&s.conn, &at(STAFF, t1), ADMIN, KeepAs::Owner),
            Err(CoreError::Denied(_))
        ));
        // A full handover isn't offered any more.
        assert!(matches!(
            handover::start(&s.conn, &at(OWNER, t1), ADMIN, KeepAs::Admin),
            Err(CoreError::Invalid(m)) if m == handover::HANDOVER_GONE
        ));
        let h = handover::start(&s.conn, &at(OWNER, t1), ADMIN, KeepAs::Owner).unwrap();
        confirmed(&s, ADMIN, t1);
        let t2 = t1 + 60_000_000_000;
        handover::accept(&s.conn, &at(ADMIN, t2), h.id).unwrap();
        let mut roles: Vec<&str> = access::active_grants(&s.conn, ADMIN, t2)
            .unwrap()
            .into_iter()
            .map(|g| g.role.key())
            .collect();
        roles.sort();
        assert_eq!(
            roles,
            vec!["admin", "owner"],
            "Owner and Global Admin together"
        );
        assert!(
            is_owner(&s.conn, OWNER, t2).unwrap(),
            "the first owner stays"
        );
    }

    /// 0094: an owner removes another owner while a Global Admin exists; the
    /// owner being removed objects once, everyone hears, and it still happens
    /// unless someone else cancels.
    #[test]
    fn an_owner_removes_an_owner_who_can_object_but_not_stop_it() {
        let s = sample();
        let t = co_owner(&s);
        confirmed(&s, OWNER, t);
        let t1 = t + 60_000_000_000;
        let r = start_removal(&s.conn, &at(OWNER, t1), MANAGER, ThenRole::Leave).unwrap();
        assert!(r.objected_at_ns.is_none());
        // Only the person being removed objects.
        assert!(matches!(
            object(&s.conn, &at(ADMIN, t1 + HOUR), r.id),
            Err(CoreError::Denied(_))
        ));
        let before: i64 = s
            .conn
            .query_row("SELECT count(*) FROM email_outbox", [], |r| r.get(0))
            .unwrap();
        let o = object(&s.conn, &at(MANAGER, t1 + HOUR), r.id).unwrap();
        assert_eq!(o.objected_at_ns, Some(t1 + HOUR));
        let after: i64 = s
            .conn
            .query_row("SELECT count(*) FROM email_outbox", [], |r| r.get(0))
            .unwrap();
        assert!(after > before, "everyone is told");
        assert!(
            object(&s.conn, &at(MANAGER, t1 + 2 * HOUR), r.id).is_err(),
            "once"
        );
        assert!(cancel_removal(&s.conn, &at(MANAGER, t1 + 2 * HOUR), r.id).is_err());
        assert_eq!(
            overview(&s.conn, &at(ADMIN, t1 + 2 * HOUR))
                .unwrap()
                .waiting[0]
                .objected_at_ns,
            Some(t1 + HOUR)
        );
        assert_eq!(run_due(&s.conn, t1 + REMOVAL_WAIT_NS).unwrap(), 1);
        assert!(!is_owner(&s.conn, MANAGER, t1 + REMOVAL_WAIT_NS).unwrap());
    }

    /// A step-down can't be objected to; another owner can cancel a removal.
    #[test]
    fn no_objecting_to_a_step_down_and_another_owner_cancels() {
        let s = sample();
        let t = co_owner(&s);
        confirmed(&s, MANAGER, t);
        let t1 = t + 60_000_000_000;
        let r = start_removal(&s.conn, &at(MANAGER, t1), MANAGER, ThenRole::Admin).unwrap();
        assert!(object(&s.conn, &at(MANAGER, t1), r.id).is_err());
        cancel_removal(&s.conn, &at(MANAGER, t1), r.id).unwrap();
        confirmed(&s, ADMIN, t1);
        let r = start_removal(
            &s.conn,
            &at(ADMIN, t1 + 60_000_000_000),
            MANAGER,
            ThenRole::Leave,
        )
        .unwrap();
        let c = cancel_removal(&s.conn, &at(OWNER, t1 + HOUR), r.id).unwrap();
        assert_eq!(c.status, RemovalStatus::Cancelled);
    }
}
