//! Hand over ownership with a 72-hour wait (#326; board 38, decision 0038).
//!
//! The owner offers the organization to someone who already holds access,
//! choosing whether they stay on as Admin or leave. The new owner accepts. Both
//! steps need a freshly confirmed authenticator code, whatever the role
//! settings say. When 72 hours have passed since acceptance, the hourly timer
//! moves the Owner role. Either side can cancel until then; both are emailed at
//! every step and every step is audited. Only the app's Owner role moves: the
//! canisters' hosting controllers and the backup identity are separate (hosting
//! runbook), and no tokens or cycles move.
//!
//! Several owners (decision 0050): the owner can instead stay on as Owner, so
//! the new person becomes a co-owner. Any owner can cancel an open handover,
//! and every owner is emailed at each step.
//!
//! Add owner (decision 0094): the co-owner offer is the only way to start one
//! now. Any owner or Global Admin offers it; the new owner is an owner as soon
//! as they accept with their code. New full handovers are refused (hand over by
//! adding the new owner, then stepping down); one already open finishes under
//! the old 72-hour rules.

use crate::access::{self, Mode, Role};
use crate::audit::{self, SYSTEM_ACTOR};
use crate::mfa::{self, CODE_REQUIRED, SETUP_REQUIRED};
use crate::{email, email_confirm, org, owners, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Starts the error when a side of a handover has no confirmed email.
pub const EMAIL_REQUIRED: &str = "confirmed email required";
/// Wait between acceptance and the change.
pub const WAIT_NS: u64 = 72 * 60 * 60 * 1_000_000_000;
/// Wait between acceptance and a new owner taking effect: none, they are an
/// owner as soon as they accept (decision 0094; it was 24 hours under 0050).
pub const CO_OWNER_WAIT_NS: u64 = 0;
/// Why a new full handover is refused (decision 0094).
pub const HANDOVER_GONE: &str =
    "hand over by adding the new owner, then stepping down; full handovers are gone";
/// How long the new owner has to accept.
pub const OFFER_NS: u64 = 7 * 24 * 60 * 60 * 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeepAs {
    Admin,
    Leave,
    /// Both stay owners: the new person becomes a co-owner (decision 0050).
    Owner,
}

impl KeepAs {
    fn key(self) -> &'static str {
        match self {
            KeepAs::Admin => "admin",
            KeepAs::Leave => "leave",
            KeepAs::Owner => "owner",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "admin" => Some(KeepAs::Admin),
            "leave" => Some(KeepAs::Leave),
            "owner" => Some(KeepAs::Owner),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Offered,
    Accepted,
    Done,
    Cancelled,
    Declined,
    Expired,
}

impl Status {
    fn from_key(k: &str) -> Option<Self> {
        Some(match k {
            "offered" => Status::Offered,
            "accepted" => Status::Accepted,
            "done" => Status::Done,
            "cancelled" => Status::Cancelled,
            "declined" => Status::Declined,
            "expired" => Status::Expired,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handover {
    pub id: i64,
    pub from: String,
    pub from_name: String,
    pub to: String,
    pub to_name: String,
    pub keep_as: KeepAs,
    pub status: Status,
    pub started_at_ns: u64,
    pub offer_ends_ns: u64,
    pub accepted_at_ns: Option<u64>,
    pub effective_at_ns: Option<u64>,
    pub closed_at_ns: Option<u64>,
    pub closed_by: Option<String>,
}

/// Someone the owner can hand over to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub principal: String,
    pub name: String,
    pub email: Option<String>,
    /// Whether they have confirmed their work email (needed to take over).
    pub email_confirmed: bool,
}

pub(crate) fn name_of(conn: &Connection, principal: &str) -> CoreResult<String> {
    let name: Option<String> = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [principal],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name.unwrap_or_else(|| {
        let short: String = principal.chars().take(11).collect();
        format!("{short}…")
    }))
}

/// Where to email someone about a handover: their confirmed email, else their
/// work email.
pub(crate) fn email_of(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    if let Some(c) = email_confirm::confirmed_email(conn, principal)? {
        return Ok(Some(c));
    }
    Ok(conn
        .query_row(
            "SELECT work_email FROM person WHERE principal = ?1 AND work_email IS NOT NULL",
            [principal],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn root(conn: &Connection) -> CoreResult<i64> {
    org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))
}

/// Does `who` hold a started, permanent Owner grant at the root (operate)?
pub(crate) fn is_owner(conn: &Connection, who: &str, now_ns: u64) -> CoreResult<bool> {
    let root = root(conn)?;
    Ok(access::active_grants(conn, who, now_ns)?.iter().any(|g| {
        g.role == Role::Owner
            && g.node_id == root
            && g.mode == Mode::Operate
            && g.valid_to_ns.is_none()
    }))
}

/// Both steps need a code confirmed in the last 15 minutes (decision 0038),
/// even where the role settings don't ask for codes.
pub(crate) fn require_code(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    let st = mfa::status(conn, ctx)?;
    if !st.enrolled {
        return Err(CoreError::Denied(format!(
            "{SETUP_REQUIRED} handing over ownership needs an authenticator app; set it up on Me"
        )));
    }
    if st.confirmed_until_ns.is_none() {
        return Err(CoreError::Denied(format!(
            "{CODE_REQUIRED} enter the code from your authenticator app"
        )));
    }
    Ok(())
}

const COLUMNS: &str = "id, from_principal, to_principal, keep_as, status, started_at_ns, \
     offer_ends_ns, accepted_at_ns, effective_at_ns, closed_at_ns, closed_by";

fn load_where(conn: &Connection, filter: &str, arg: i64) -> CoreResult<Option<Handover>> {
    let row = conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM ownership_handover WHERE {filter} ORDER BY id DESC LIMIT 1"
            ),
            [arg],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                ))
            },
        )
        .optional()?;
    let Some((id, from, to, keep, status, started, ends, acc, eff, closed, by)) = row else {
        return Ok(None);
    };
    Ok(Some(Handover {
        id,
        from_name: name_of(conn, &from)?,
        to_name: name_of(conn, &to)?,
        from,
        to,
        keep_as: KeepAs::from_key(&keep).ok_or_else(|| CoreError::Db("bad keep_as".into()))?,
        status: Status::from_key(&status).ok_or_else(|| CoreError::Db("bad status".into()))?,
        started_at_ns: started as u64,
        offer_ends_ns: ends as u64,
        accepted_at_ns: acc.map(|v| v as u64),
        effective_at_ns: eff.map(|v| v as u64),
        closed_at_ns: closed.map(|v| v as u64),
        closed_by: by,
    }))
}

fn get(conn: &Connection, id: i64) -> CoreResult<Handover> {
    load_where(conn, "id = ?1", id)?.ok_or_else(|| CoreError::NotFound(format!("handover {id}")))
}

/// Emails both people (and the owner's alert address, once) about a step.
fn tell_both(
    conn: &Connection,
    ctx: &Ctx,
    h: &Handover,
    subject: &str,
    text: &str,
) -> CoreResult<()> {
    let mut sent: Vec<String> = Vec::new();
    for who in [&h.from, &h.to] {
        if let Some(to) = email_of(conn, who)? {
            if !sent.contains(&to) {
                email::enqueue(conn, ctx, "owner_handover", &to, subject, text, None)?;
                sent.push(to);
            }
        }
    }
    // Every owner hears about it, so a co-owner can cancel (decision 0050).
    for who in crate::owners::owner_principals(conn, ctx.now_ns)? {
        if let Some(to) = email_confirm::confirmed_email(conn, &who)? {
            if !sent.contains(&to) {
                email::enqueue(conn, ctx, "owner_handover", &to, subject, text, None)?;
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

pub(crate) fn org_name(conn: &Connection) -> CoreResult<String> {
    Ok(conn
        .query_row(
            "SELECT name FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn audit_step(conn: &Connection, ctx: &Ctx, action: &str, h: &Handover) -> CoreResult<()> {
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .record(&format!("ownership_handover:{}", h.id))
            .after(format!("{}|{}|{}", h.from, h.to, h.keep_as.key()).as_bytes()),
    )?;
    Ok(())
}

/// People the owner can hand over to: anyone else holding access now.
pub fn candidates(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Candidate>> {
    if !is_owner(conn, &ctx.actor, ctx.now_ns)?
        && !owners::acts_as_admin(conn, &ctx.actor, ctx.now_ns)?
    {
        return Err(CoreError::Denied(
            "only an owner hands over ownership, and a Global Admin adds a co-owner".into(),
        ));
    }
    let mut s = conn.prepare(
        "SELECT DISTINCT principal FROM access_grant
         WHERE revoked_at_ns IS NULL AND valid_from_ns <= ?1
           AND (valid_to_ns IS NULL OR valid_to_ns > ?1) AND principal <> ?2
         ORDER BY principal",
    )?;
    let who: Vec<String> = s
        .query_map((ctx.now_ns as i64, &ctx.actor), |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let owners = crate::owners::owner_principals(conn, ctx.now_ns)?;
    let mut out = Vec::with_capacity(who.len());
    for p in who.into_iter().filter(|p| !owners.contains(p)) {
        out.push(Candidate {
            name: name_of(conn, &p)?,
            email: email_of(conn, &p)?,
            email_confirmed: email_confirm::confirmed_email(conn, &p)?.is_some(),
            principal: p,
        });
    }
    out.sort_by_key(|c| c.name.to_lowercase());
    Ok(out)
}

/// The open handover the caller is part of, or else the newest one they were
/// part of (to show how it ended).
pub fn current(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<Handover>> {
    let mine = |h: &Handover| h.from == ctx.actor || h.to == ctx.actor;
    if let Some(h) = load_where(conn, "status IN ('offered', 'accepted') AND ?1 = ?1", 0)? {
        if mine(&h)
            || is_owner(conn, &ctx.actor, ctx.now_ns)?
            || owners::acts_as_admin(conn, &ctx.actor, ctx.now_ns)?
        {
            return Ok(Some(h));
        }
        return Ok(None);
    }
    let last = load_where(conn, "?1 = ?1", 0)?;
    Ok(last.filter(|h| mine(h)))
}

/// The wait after acceptance: 72 hours for a handover already open, none for a
/// new owner (0094).
pub fn wait_ns(keep_as: KeepAs) -> u64 {
    if keep_as == KeepAs::Owner {
        CO_OWNER_WAIT_NS
    } else {
        WAIT_NS
    }
}

fn wait_hours(keep_as: KeepAs) -> u64 {
    wait_ns(keep_as) / (60 * 60 * 1_000_000_000)
}

/// Add owner (decision 0094): any owner or Global Admin offers ownership to
/// `to`, who must hold access now. Only `KeepAs::Owner` starts; a full
/// handover is refused.
pub fn start(conn: &Connection, ctx: &Ctx, to: &str, keep_as: KeepAs) -> CoreResult<Handover> {
    if keep_as != KeepAs::Owner {
        return Err(CoreError::Invalid(HANDOVER_GONE.into()));
    }
    if !owners::can_manage_owners(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only an owner or a Global Admin adds an owner".into(),
        ));
    }
    offer(conn, ctx, to, keep_as)
}

/// A full handover as it worked before 0094, so tests can open one the way
/// installs still may have open.
#[cfg(test)]
pub(crate) fn start_legacy(
    conn: &Connection,
    ctx: &Ctx,
    to: &str,
    keep_as: KeepAs,
) -> CoreResult<Handover> {
    if !is_owner(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only an owner hands over ownership".into(),
        ));
    }
    offer(conn, ctx, to, keep_as)
}

fn offer(conn: &Connection, ctx: &Ctx, to: &str, keep_as: KeepAs) -> CoreResult<Handover> {
    require_code(conn, ctx)?;
    if access::active_grants(conn, to, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Invalid(
            "the new owner must already have access; invite them first".into(),
        ));
    }
    open_offer(conn, ctx, to, keep_as)
}

/// An owner invite (decision 0095) turns into the same owner offer once the
/// invited person has signed in with the invited email. `ctx.actor` is the
/// inviter, who entered their authenticator code when sending the invite and
/// must still be able to add owners; the new owner has no access yet.
pub(crate) fn offer_from_invite(conn: &Connection, ctx: &Ctx, to: &str) -> CoreResult<Handover> {
    if !owners::can_manage_owners(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Invalid(
            "this invite can no longer be used: the person who sent it can no longer add owners; \
             ask an owner for a new one"
                .into(),
        ));
    }
    open_offer(conn, ctx, to, KeepAs::Owner)
}

/// Whether `who` is named in an open owner offer they can still accept: they
/// may then set up an authenticator and accept before holding any access.
pub fn offered_to(conn: &Connection, who: &str, now_ns: u64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM ownership_handover
         WHERE to_principal = ?1 AND status = 'offered' AND offer_ends_ns > ?2)",
        (who, now_ns as i64),
        |r| r.get(0),
    )?)
}

fn open_offer(conn: &Connection, ctx: &Ctx, to: &str, keep_as: KeepAs) -> CoreResult<Handover> {
    if to == ctx.actor {
        return Err(CoreError::Invalid(
            "you already own the organization".into(),
        ));
    }
    if is_owner(conn, to, ctx.now_ns)? {
        return Err(CoreError::Invalid(format!(
            "{} is already an owner",
            name_of(conn, to)?
        )));
    }
    // Both sides need an email they have confirmed, so the owner can always be
    // reached and alerts never go to an unproven address (decision 0042).
    if email_confirm::confirmed_email(conn, &ctx.actor)?.is_none() {
        return Err(CoreError::Invalid(format!(
            "{EMAIL_REQUIRED}: confirm your own work email in Me first"
        )));
    }
    if email_confirm::confirmed_email(conn, to)?.is_none() {
        return Err(CoreError::Invalid(format!(
            "{EMAIL_REQUIRED}: {} must confirm their work email in Me first",
            name_of(conn, to)?
        )));
    }
    let open: i64 = conn.query_row(
        "SELECT count(*) FROM ownership_handover WHERE status IN ('offered', 'accepted')",
        [],
        |r| r.get(0),
    )?;
    if open > 0 {
        return Err(CoreError::Invalid(
            "a handover is already open; cancel it first".into(),
        ));
    }
    conn.execute(
        "INSERT INTO ownership_handover
             (from_principal, to_principal, keep_as, status, started_at_ns, offer_ends_ns)
         VALUES (?1, ?2, ?3, 'offered', ?4, ?5)",
        (
            &ctx.actor,
            to,
            keep_as.key(),
            ctx.now_ns as i64,
            ctx.now_ns.saturating_add(OFFER_NS) as i64,
        ),
    )?;
    let h = get(conn, conn.last_insert_rowid())?;
    audit_step(conn, ctx, "org.owner.handover.start", &h)?;
    let org = org_name(conn)?;
    tasks::assign(
        conn,
        ctx,
        to,
        &format!("Accept or decline ownership of {org}"),
        &format!("handover:{}", h.id),
        Some(root(conn)?),
        None,
    )?;
    tell_both(
        conn,
        ctx,
        &h,
        &format!("Ownership handover of {org} started"),
        &format!(
            "{} started {} {org} on Business OS {} {}. {} has 7 days to accept in the app, \
             with an authenticator code. {}, and any owner, any Global Admin or {} can cancel \
             until then. Afterwards {} {}. If you didn't expect this, cancel it in Settings, \
             Owners.",
            h.from_name,
            if keep_as == KeepAs::Owner {
                "adding an owner to"
            } else {
                "handing over"
            },
            if keep_as == KeepAs::Owner { ":" } else { "to" },
            h.to_name,
            h.to_name,
            if wait_ns(keep_as) == 0 {
                "They are an owner as soon as they accept".to_string()
            } else {
                format!(
                    "After acceptance there is a {}-hour wait",
                    wait_hours(keep_as)
                )
            },
            h.to_name,
            h.from_name,
            match keep_as {
                KeepAs::Admin => "stays on as Global Admin",
                KeepAs::Leave => "leaves the organization",
                KeepAs::Owner => "keeps their own role; the current owners stay owners",
            }
        ),
    )?;
    Ok(h)
}

/// The named new owner accepts; the change happens 72 hours later.
pub fn accept(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Handover> {
    let h = get(conn, id)?;
    if h.to != ctx.actor {
        return Err(CoreError::Denied("only the person named can accept".into()));
    }
    if h.status != Status::Offered || h.offer_ends_ns <= ctx.now_ns {
        return Err(CoreError::Invalid(
            "this handover can't be accepted any more".into(),
        ));
    }
    if email_confirm::confirmed_email(conn, &ctx.actor)?.is_none() {
        return Err(CoreError::Invalid(format!(
            "{EMAIL_REQUIRED}: confirm your work email in Me first"
        )));
    }
    require_code(conn, ctx)?;
    let effective = ctx.now_ns.saturating_add(wait_ns(h.keep_as));
    conn.execute(
        "UPDATE ownership_handover SET status = 'accepted', accepted_at_ns = ?2, effective_at_ns = ?3
         WHERE id = ?1",
        (id, ctx.now_ns as i64, effective as i64),
    )?;
    tasks::finish_record(conn, ctx, &format!("handover:{id}"))?;
    let h = get(conn, id)?;
    audit_step(conn, ctx, "org.owner.handover.accept", &h)?;
    if effective <= ctx.now_ns {
        // A new owner takes effect at once (0094); the done email says so.
        take_effect(conn, h, ctx.now_ns)?;
        return get(conn, id);
    }
    let org = org_name(conn)?;
    tell_both(
        conn,
        ctx,
        &h,
        &format!("Ownership handover of {org} accepted"),
        &format!(
            "{} accepted ownership of {org}. The change happens in {} hours. Any owner, or {}, \
             can cancel until then in Admin, Owner.",
            h.to_name,
            wait_hours(h.keep_as),
            h.to_name
        ),
    )?;
    Ok(h)
}

/// Either side ends an open handover: the new owner declines an offer, or
/// either cancels before the wait ends.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Handover> {
    let h = get(conn, id)?;
    if h.from != ctx.actor
        && h.to != ctx.actor
        && !is_owner(conn, &ctx.actor, ctx.now_ns)?
        && !owners::acts_as_admin(conn, &ctx.actor, ctx.now_ns)?
    {
        return Err(CoreError::Denied(
            "only an owner or the person named can cancel a handover".into(),
        ));
    }
    if !matches!(h.status, Status::Offered | Status::Accepted) {
        return Err(CoreError::Invalid("this handover has already ended".into()));
    }
    let status = if h.status == Status::Offered && h.to == ctx.actor {
        "declined"
    } else {
        "cancelled"
    };
    conn.execute(
        "UPDATE ownership_handover SET status = ?2, closed_at_ns = ?3, closed_by = ?4 WHERE id = ?1",
        (id, status, ctx.now_ns as i64, &ctx.actor),
    )?;
    tasks::finish_record(conn, ctx, &format!("handover:{id}"))?;
    let h = get(conn, id)?;
    audit_step(conn, ctx, &format!("org.owner.handover.{status}"), &h)?;
    let org = org_name(conn)?;
    let by = name_of(conn, &ctx.actor)?;
    tell_both(
        conn,
        ctx,
        &h,
        &format!("Ownership handover of {org} {status}"),
        &format!("{by} {status} the ownership handover of {org}. Nothing has changed."),
    )?;
    Ok(h)
}

/// Hourly: offers past 7 days expire, and accepted handovers past their wait
/// take effect. Returns how many took effect.
pub fn run_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx {
        actor: SYSTEM_ACTOR.into(),
        now_ns,
    };
    if let Some(h) = load_where(
        conn,
        "status = 'offered' AND offer_ends_ns <= ?1",
        now_ns as i64,
    )? {
        conn.execute(
            "UPDATE ownership_handover SET status = 'expired', closed_at_ns = ?2, closed_by = ?3
             WHERE id = ?1",
            (h.id, now_ns as i64, SYSTEM_ACTOR),
        )?;
        tasks::finish_record(conn, &ctx, &format!("handover:{}", h.id))?;
        audit_step(conn, &ctx, "org.owner.handover.expired", &h)?;
        let org = org_name(conn)?;
        tell_both(
            conn,
            &ctx,
            &h,
            &format!("Ownership handover of {org} expired"),
            &format!(
                "{} didn't accept within 7 days, so nothing has changed.",
                h.to_name
            ),
        )?;
    }
    let Some(h) = load_where(
        conn,
        "status = 'accepted' AND effective_at_ns <= ?1",
        now_ns as i64,
    )?
    else {
        return Ok(0);
    };
    take_effect(conn, h, now_ns)
}

/// Moves the Owner role for an accepted handover whose wait is over. Returns 1
/// when it took effect, 0 when it was cancelled because the person who started
/// it no longer has the right.
fn take_effect(conn: &Connection, h: Handover, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx {
        actor: SYSTEM_ACTOR.into(),
        now_ns,
    };
    let org = org_name(conn)?;
    let from_ok = if h.keep_as == KeepAs::Owner {
        owners::can_manage_owners(conn, &h.from, now_ns)?
    } else {
        is_owner(conn, &h.from, now_ns)?
    };
    if !from_ok {
        conn.execute(
            "UPDATE ownership_handover SET status = 'cancelled', closed_at_ns = ?2, closed_by = ?3
             WHERE id = ?1",
            (h.id, now_ns as i64, SYSTEM_ACTOR),
        )?;
        audit_step(conn, &ctx, "org.owner.handover.cancelled", &h)?;
        tell_both(
            conn,
            &ctx,
            &h,
            &format!("Ownership handover of {org} cancelled"),
            &format!(
                "{} no longer has the right to make this change, so it was cancelled.",
                h.from_name
            ),
        )?;
        return Ok(0);
    }
    let root = root(conn)?;
    let add = |who: &str, role: Role| {
        conn.execute(
            "INSERT INTO access_grant
                 (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns)
             VALUES (?1, ?2, ?3, 'operate', ?4, NULL, ?5, ?4)",
            (who, role.key(), root, now_ns as i64, &h.from),
        )
    };
    let end_all = |who: &str| {
        conn.execute(
            "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3
             WHERE principal = ?1 AND revoked_at_ns IS NULL",
            (who, now_ns as i64, SYSTEM_ACTOR),
        )
    };
    // One role per person (0048): the new owner's earlier role ends, except
    // Global Admin, which may be held with Owner (0088 point 9, 0094).
    conn.execute(
        "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3
         WHERE principal = ?1 AND revoked_at_ns IS NULL AND role != 'admin'",
        (&h.to, now_ns as i64, SYSTEM_ACTOR),
    )?;
    add(&h.to, Role::Owner)?;
    if h.keep_as != KeepAs::Owner {
        end_all(&h.from)?;
    }
    if h.keep_as == KeepAs::Admin {
        add(&h.from, Role::Admin)?;
    }
    conn.execute(
        "UPDATE ownership_handover SET status = 'done', closed_at_ns = ?2, closed_by = ?3 WHERE id = ?1",
        (h.id, now_ns as i64, SYSTEM_ACTOR),
    )?;
    let h = get(conn, h.id)?;
    audit_step(conn, &ctx, "org.owner.handover.done", &h)?;
    tell_both(
        conn,
        &ctx,
        &h,
        &format!("{} now owns {org}", h.to_name),
        &format!(
            "The ownership {} of {org} is done: {} {}{}. Hosting control and the \
             backup identity are separate and move only by the hosting runbook.",
            if h.keep_as == KeepAs::Owner {
                "sharing"
            } else {
                "handover"
            },
            h.to_name,
            if h.keep_as == KeepAs::Owner {
                "is a co-owner"
            } else {
                "is the owner"
            },
            match h.keep_as {
                KeepAs::Admin => format!(" and {} is Global Admin", h.from_name),
                KeepAs::Leave => format!(" and {} has left", h.from_name),
                KeepAs::Owner => " alongside the other owners".to_string(),
            }
        ),
    )?;
    // Owner alerts follow the new sole owner to their confirmed email; a
    // co-owner gets alerts at their own confirmed email anyway (0050). Either
    // way they are asked to check where alerts go.
    if h.keep_as != KeepAs::Owner {
        if let Some(addr) = email_confirm::confirmed_email(conn, &h.to)? {
            email::set_owner_address(conn, &addr)?;
        }
    }
    tasks::assign(
        conn,
        &ctx,
        &h.to,
        "Check where owner alerts go",
        &format!("handover:{}", h.id),
        Some(root),
        None,
    )?;
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ADMIN, MANAGER, OWNER, STAFF};

    const HOUR: u64 = 60 * 60 * 1_000_000_000;

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }

    /// Sets up an authenticator for `who` and confirms a code at `now`.
    fn confirmed(s: &Sample, who: &str, now: u64) {
        let secret = [7u8; mfa::SECRET_LEN];
        let code = |t: u64| format!("{:06}", mfa::hotp(&secret, t / 1_000_000_000 / 30));
        if !mfa::status(&s.conn, &at(who, now)).unwrap().enrolled {
            mfa::enroll(&s.conn, &at(who, now), &secret, &code(now)).unwrap();
        }
        let later = now + 31 * 1_000_000_000;
        assert!(mfa::confirm(&s.conn, &at(who, later), &code(later)).unwrap());
    }

    /// Gives the owner, admin and manager confirmed work emails.
    fn emails(s: &Sample) {
        for (who, addr) in [
            (OWNER, "owner@example.com"),
            (ADMIN, "admin@example.com"),
            (MANAGER, "manager@example.com"),
        ] {
            email_confirm::confirm_for_test(&s.conn, who, addr);
        }
    }

    fn roles(s: &Sample, who: &str, now: u64) -> Vec<(Role, i64)> {
        let mut v: Vec<_> = access::active_grants(&s.conn, who, now)
            .unwrap()
            .into_iter()
            .map(|g| (g.role, g.node_id))
            .collect();
        v.sort_by_key(|(r, n)| (r.key(), *n));
        v
    }

    const T0: u64 = 1_825_848_000 * 1_000_000_000;

    #[test]
    fn handover_waits_72_hours_then_moves_the_owner_role() {
        let s = sample();
        emails(&s);
        confirmed(&s, OWNER, T0);
        let t1 = T0 + 60 * 1_000_000_000;
        let h = start_legacy(&s.conn, &at(OWNER, t1), ADMIN, KeepAs::Admin).unwrap();
        assert_eq!(h.status, Status::Offered);
        let open: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM task WHERE record = ?1 AND done_at_ns IS NULL",
                [format!("handover:{}", h.id)],
                |r| r.get(0),
            )
            .unwrap_or(1);
        assert_eq!(open, 1, "the new owner gets a task");

        confirmed(&s, ADMIN, t1);
        let t2 = t1 + 60 * 1_000_000_000;
        let h = accept(&s.conn, &at(ADMIN, t2), h.id).unwrap();
        assert_eq!(h.status, Status::Accepted);
        assert_eq!(h.effective_at_ns, Some(t2 + WAIT_NS));

        assert_eq!(
            run_due(&s.conn, t2 + WAIT_NS - HOUR).unwrap(),
            0,
            "nothing changes during the wait"
        );
        assert!(is_owner(&s.conn, OWNER, t2 + WAIT_NS - HOUR).unwrap());

        let t3 = t2 + WAIT_NS;
        assert_eq!(run_due(&s.conn, t3).unwrap(), 1);
        assert!(is_owner(&s.conn, ADMIN, t3).unwrap());
        assert_eq!(
            roles(&s, OWNER, t3),
            vec![(Role::Admin, s.root)],
            "the old owner stays as Global Admin"
        );
        assert_eq!(get(&s.conn, h.id).unwrap().status, Status::Done);
        let steps: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action LIKE 'org.owner.handover.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(steps, 3, "start, accept, done");
        assert_eq!(run_due(&s.conn, t3 + HOUR).unwrap(), 0, "happens once");
    }

    #[test]
    fn leaving_removes_all_of_the_old_owners_access() {
        let s = sample();
        emails(&s);
        confirmed(&s, OWNER, T0);
        let h = start_legacy(
            &s.conn,
            &at(OWNER, T0 + 60_000_000_000),
            MANAGER,
            KeepAs::Leave,
        )
        .unwrap();
        confirmed(&s, MANAGER, T0);
        accept(&s.conn, &at(MANAGER, T0 + 120_000_000_000), h.id).unwrap();
        let t = T0 + 120_000_000_000 + WAIT_NS;
        run_due(&s.conn, t).unwrap();
        assert!(roles(&s, OWNER, t).is_empty());
        assert!(is_owner(&s.conn, MANAGER, t).unwrap());
    }

    #[test]
    fn both_steps_need_a_fresh_code() {
        let s = sample();
        emails(&s);
        let e = start_legacy(&s.conn, &at(OWNER, T0), ADMIN, KeepAs::Admin).unwrap_err();
        assert!(
            matches!(&e, CoreError::Denied(m) if m.starts_with(SETUP_REQUIRED)),
            "{e:?}"
        );
        confirmed(&s, OWNER, T0);
        let late = T0 + 20 * 60 * 1_000_000_000;
        let e = start_legacy(&s.conn, &at(OWNER, late), ADMIN, KeepAs::Admin).unwrap_err();
        assert!(
            matches!(&e, CoreError::Denied(m) if m.starts_with(CODE_REQUIRED)),
            "a code covers 15 minutes"
        );
        confirmed(&s, OWNER, late);
        let h = start_legacy(
            &s.conn,
            &at(OWNER, late + 60_000_000_000),
            ADMIN,
            KeepAs::Admin,
        )
        .unwrap();
        let e = accept(&s.conn, &at(ADMIN, late + 60_000_000_000), h.id).unwrap_err();
        assert!(
            matches!(&e, CoreError::Denied(m) if m.starts_with(SETUP_REQUIRED)),
            "{e:?}"
        );
    }

    #[test]
    fn either_side_cancels_and_nothing_changes() {
        let s = sample();
        emails(&s);
        confirmed(&s, OWNER, T0);
        let t = T0 + 60_000_000_000;
        let h = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap();
        assert!(matches!(
            cancel(&s.conn, &at(STAFF, t), h.id),
            Err(CoreError::Denied(_))
        ));
        let d = cancel(&s.conn, &at(ADMIN, t), h.id).unwrap();
        assert_eq!(d.status, Status::Declined);

        let h = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap();
        confirmed(&s, ADMIN, t);
        accept(&s.conn, &at(ADMIN, t + 60_000_000_000), h.id).unwrap();
        let c = cancel(&s.conn, &at(OWNER, t + 2 * HOUR), h.id).unwrap();
        assert_eq!(c.status, Status::Cancelled);
        assert_eq!(run_due(&s.conn, t + WAIT_NS + 2 * HOUR).unwrap(), 0);
        assert!(is_owner(&s.conn, OWNER, t + WAIT_NS + 2 * HOUR).unwrap());
        assert!(!is_owner(&s.conn, ADMIN, t + WAIT_NS + 2 * HOUR).unwrap());
    }

    #[test]
    fn one_open_handover_only_owner_starts_and_offers_expire() {
        let s = sample();
        emails(&s);
        confirmed(&s, OWNER, T0);
        confirmed(&s, ADMIN, T0);
        let t = T0 + 60_000_000_000;
        assert!(matches!(
            start_legacy(&s.conn, &at(ADMIN, t), STAFF, KeepAs::Admin),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            start_legacy(&s.conn, &at(OWNER, t), OWNER, KeepAs::Admin),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            start_legacy(&s.conn, &at(OWNER, t), "nobody", KeepAs::Admin),
            Err(CoreError::Invalid(_))
        ));
        let h = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap();
        assert!(matches!(
            start_legacy(&s.conn, &at(OWNER, t), STAFF, KeepAs::Admin),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            accept(&s.conn, &at(STAFF, t), h.id),
            Err(CoreError::Denied(_))
        ));
        run_due(&s.conn, t + OFFER_NS).unwrap();
        assert_eq!(get(&s.conn, h.id).unwrap().status, Status::Expired);
        assert!(accept(&s.conn, &at(ADMIN, t + OFFER_NS), h.id).is_err());
        let c = candidates(&s.conn, &ctx(OWNER)).unwrap();
        assert!(c.iter().any(|c| c.principal == ADMIN) && c.iter().all(|c| c.principal != OWNER));
        // Admins see candidates too: they add co-owners (0051); staff don't.
        assert!(candidates(&s.conn, &ctx(ADMIN)).is_ok());
        assert!(candidates(&s.conn, &ctx(STAFF)).is_err());
        assert_eq!(
            current(&s.conn, &at(ADMIN, t)).unwrap().unwrap().status,
            Status::Expired
        );
        assert!(current(&s.conn, &at(STAFF, t)).unwrap().is_none());
    }

    #[test]
    fn both_sides_need_a_confirmed_email() {
        let s = sample();
        confirmed(&s, OWNER, T0);
        let t = T0 + 60_000_000_000;
        let e = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap_err();
        assert!(
            matches!(&e, CoreError::Invalid(m) if m.starts_with(EMAIL_REQUIRED) && m.contains("your own")),
            "{e:?}"
        );
        email_confirm::confirm_for_test(&s.conn, OWNER, "owner@example.com");
        let e = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap_err();
        assert!(
            matches!(&e, CoreError::Invalid(m) if m.starts_with(EMAIL_REQUIRED) && !m.contains("your own")),
            "{e:?}"
        );
        // A work email in the directory isn't enough.
        s.conn
            .execute(
                "INSERT INTO person (display_name, work_email, principal, updated_by, updated_at_ns)
                 VALUES ('Ada', 'admin@example.com', ?1, 'test', 0)",
                [ADMIN],
            )
            .unwrap();
        assert!(start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).is_err());
        email_confirm::confirm_for_test(&s.conn, ADMIN, "ada@example.com");
        let h = start_legacy(&s.conn, &at(OWNER, t), ADMIN, KeepAs::Admin).unwrap();
        let to_ada: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM email_outbox WHERE to_addr = 'ada@example.com'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(to_ada, 1, "handover emails go to the confirmed address");
        confirmed(&s, ADMIN, t);
        accept(&s.conn, &at(ADMIN, t + 60_000_000_000), h.id).unwrap();
    }
}
