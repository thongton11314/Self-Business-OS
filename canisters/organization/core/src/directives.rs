//! Directives and correction requests (#316, board 36).
//!
//! An overseer (the owner, or anyone with oversee access above a place) sends
//! someone who works at a place under them a directive (something to do) or a
//! correction request (fix a linked record), with a due date. It lands in the
//! recipient's Tasks and the Monday digest. They answer; the sender closes it.
//! Open ones that are late go to the recipient's manager in the tree after 3
//! days and to the owner after 7 (`check`, hourly). A correction request gives
//! no new rights: the record's owner fixes it with the rights they have, and
//! the overseer still can't edit it.

use crate::access::{self, Mode, Role};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

pub const MAX_TEXT: usize = 2000;
/// Days late before the manager hears, then the owner.
pub const TO_MANAGER_DAYS: i64 = 3;
pub const TO_OWNER_DAYS: i64 = 7;
/// Open directives one sender may have at a time.
pub const MAX_OPEN_SENT: i64 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Directive,
    Correction,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Directive => "directive",
            Kind::Correction => "correction",
        }
    }
    fn from_key(k: &str) -> Kind {
        if k == "correction" {
            Kind::Correction
        } else {
            Kind::Directive
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Answered,
    Closed,
}

impl Status {
    fn from_key(k: &str) -> Status {
        match k {
            "answered" => Status::Answered,
            "closed" => Status::Closed,
            _ => Status::Open,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewDirective {
    pub kind: Kind,
    pub recipient: String,
    pub node_id: i64,
    pub record: Option<String>,
    pub text: String,
    pub due_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub id: i64,
    pub kind: Kind,
    pub sender: String,
    pub sender_name: Option<String>,
    pub recipient: String,
    pub recipient_name: Option<String>,
    pub node_id: i64,
    pub node_name: String,
    pub record: Option<String>,
    pub text: String,
    pub due_date: String,
    pub status: Status,
    pub answer: String,
    /// Days past the due date while open (a weekend due date counts from Monday).
    pub days_late: i64,
    pub escalation: u8,
    pub escalated_to: Option<String>,
    pub escalated_name: Option<String>,
    pub created_at_ns: u64,
    /// The caller sent it (or owns the organization) and may close it.
    pub can_close: bool,
    /// The caller is the recipient and may answer it.
    pub can_answer: bool,
}

/// Someone the caller may send a directive to, at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub principal: String,
    pub name: Option<String>,
    pub role: String,
    pub node_id: i64,
    pub node_name: String,
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("directives need a signed-in user".into()));
    }
    Ok(())
}

fn root(conn: &Connection) -> CoreResult<i64> {
    crate::org::root(conn)?.ok_or_else(|| CoreError::NotFound("no organization yet".into()))
}

fn person_name(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1 LIMIT 1",
            [principal],
            |r| r.get(0),
        )
        .optional()?)
}

fn node_name(conn: &Connection, id: i64) -> CoreResult<String> {
    Ok(conn
        .query_row("SELECT name FROM node WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .unwrap_or_default())
}

/// May the caller direct people at `node`? The owner may anywhere below the
/// organization; anyone else needs an oversee grant strictly above the place.
fn may_direct(
    conn: &Connection,
    ctx: &Ctx,
    node: i64,
    grants: &[access::Grant],
) -> CoreResult<bool> {
    let top = root(conn)?;
    if node == top {
        return Ok(false);
    }
    if crate::ops::has_owner_powers(conn, ctx).unwrap_or(false) {
        return Ok(true);
    }
    let anc = access::ancestors(conn, node)?;
    Ok(grants
        .iter()
        .any(|g| g.mode == Mode::Oversee && g.node_id != node && anc.contains(&g.node_id)))
}

/// Active grants at exactly `node`, as (principal, role label), oldest first.
fn people_at(
    conn: &Connection,
    node: i64,
    now_ns: u64,
) -> CoreResult<Vec<(String, String, String)>> {
    let rows: Vec<(String, String, String, Option<i64>)> = conn
        .prepare_cached(
            "SELECT principal, role, mode, custom_role_id FROM access_grant
             WHERE node_id = ?1 AND revoked_at_ns IS NULL AND valid_from_ns <= ?2
               AND (valid_to_ns IS NULL OR valid_to_ns > ?2)
             ORDER BY id",
        )?
        .query_map(params![node, now_ns as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (p, role, mode, custom) in rows {
        let label = match custom {
            Some(id) => crate::roles::custom_name(conn, id)?,
            None => Role::from_key(&role)
                .map(crate::invitations::role_label)
                .unwrap_or("")
                .to_string(),
        };
        out.push((p, label, mode));
    }
    Ok(out)
}

/// People the caller may send a directive to, by place.
pub fn recipients(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Recipient>> {
    signed_in(ctx)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let nodes: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, name FROM node WHERE status = 'active' AND kind <> 'organization'
             ORDER BY name, id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, name) in nodes {
        if !may_direct(conn, ctx, id, &grants)? {
            continue;
        }
        for (p, role, _) in people_at(conn, id, ctx.now_ns)? {
            if p == ctx.actor
                || out
                    .iter()
                    .any(|r: &Recipient| r.principal == p && r.node_id == id)
            {
                continue;
            }
            out.push(Recipient {
                name: person_name(conn, &p)?,
                principal: p,
                role,
                node_id: id,
                node_name: name.clone(),
            });
        }
    }
    Ok(out)
}

fn clean_record(record: Option<&str>) -> CoreResult<Option<String>> {
    let Some(r) = record.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    let ok = r.len() <= 64
        && r.split_once(':').is_some_and(|(k, id)| {
            !k.is_empty()
                && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                && id.parse::<i64>().is_ok_and(|n| n > 0)
        });
    if !ok {
        return Err(CoreError::Invalid("a record looks like bill:12".into()));
    }
    Ok(Some(r.to_string()))
}

fn clean_text(text: &str) -> CoreResult<String> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > MAX_TEXT {
        return Err(CoreError::Invalid(format!(
            "say what you need in 1 to {MAX_TEXT} characters"
        )));
    }
    Ok(t.to_string())
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut s: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        s.push('…');
    }
    s
}

fn add_task(
    conn: &Connection,
    ctx: &Ctx,
    who: &str,
    title: &str,
    due: Option<&str>,
    id: i64,
    node: i64,
) -> CoreResult<()> {
    let title: String = title
        .chars()
        .take(200)
        .collect::<String>()
        .replace(['\r', '\n'], " ");
    conn.execute(
        "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
         VALUES (?1, 'reminder', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![who, title, due, format!("directive:{id}"), node, ctx.actor, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Sends a directive or correction request. Returns its id.
pub fn send(conn: &Connection, ctx: &Ctx, d: &NewDirective) -> CoreResult<i64> {
    signed_in(ctx)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if !may_direct(conn, ctx, d.node_id, &grants)? {
        audit::record(
            conn,
            ctx,
            &audit::Event::denied("directive.send").node(d.node_id),
        )
        .ok();
        return Err(CoreError::Denied(
            "you can send directives only to places under you".into(),
        ));
    }
    if d.recipient == ctx.actor {
        return Err(CoreError::Invalid("send it to someone else".into()));
    }
    if !people_at(conn, d.node_id, ctx.now_ns)?
        .iter()
        .any(|(p, _, _)| *p == d.recipient)
    {
        return Err(CoreError::Invalid(
            "that person doesn't work at that place".into(),
        ));
    }
    let text = clean_text(&d.text)?;
    let record = clean_record(d.record.as_deref())?;
    if d.kind == Kind::Correction && record.is_none() {
        return Err(CoreError::Invalid(
            "a correction request links the record to fix".into(),
        ));
    }
    let due = d.due_date.trim();
    localtime::day_number(due)
        .ok_or_else(|| CoreError::Invalid("the due date must be YYYY-MM-DD".into()))?;
    let today = localtime::local_date(ctx.now_ns, &crate::home::org_time_zone(conn)?);
    if due < today.as_str() {
        return Err(CoreError::Invalid("the due date has passed".into()));
    }
    let open: i64 = conn.query_row(
        "SELECT count(*) FROM directive WHERE sender = ?1 AND status <> 'closed'",
        [&ctx.actor],
        |r| r.get(0),
    )?;
    if open >= MAX_OPEN_SENT {
        return Err(CoreError::Invalid(format!(
            "you have {MAX_OPEN_SENT} open directives; close some first"
        )));
    }
    conn.execute(
        "INSERT INTO directive (kind, sender, recipient, node_id, record, text, due_date, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            d.kind.key(),
            ctx.actor,
            d.recipient,
            d.node_id,
            record,
            text,
            due,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let from = person_name(conn, &ctx.actor)?.unwrap_or_else(|| "Your overseer".into());
    let what = match d.kind {
        Kind::Directive => "Directive",
        Kind::Correction => "Correction request",
    };
    add_task(
        conn,
        ctx,
        &d.recipient,
        &format!("{what} from {from}: {}", first_line(&text)),
        Some(due),
        id,
        d.node_id,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("directive.send")
            .node(d.node_id)
            .record(&format!("directive:{id}"))
            .after(format!("{}|{}|{due}|{record:?}", d.kind.key(), d.recipient).as_bytes()),
    )?;
    Ok(id)
}

fn load(conn: &Connection, id: i64) -> CoreResult<(String, String, i64, Status)> {
    let (sender, recipient, node, status): (String, String, i64, String) = conn
        .query_row(
            "SELECT sender, recipient, node_id, status FROM directive WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("directive {id}")))?;
    Ok((sender, recipient, node, Status::from_key(&status)))
}

/// The recipient answers (or marks it done, with a note). The sender gets a
/// task to close it.
pub fn answer(conn: &Connection, ctx: &Ctx, id: i64, text: &str) -> CoreResult<()> {
    signed_in(ctx)?;
    let (sender, recipient, node, status) = load(conn, id)?;
    if recipient != ctx.actor {
        return Err(CoreError::NotFound(format!("directive {id}")));
    }
    if status == Status::Closed {
        return Err(CoreError::Invalid("it was closed".into()));
    }
    let text = text.trim();
    if text.chars().count() > MAX_TEXT {
        return Err(CoreError::Invalid(format!("at most {MAX_TEXT} characters")));
    }
    let answer = if text.is_empty() { "Done." } else { text };
    conn.execute(
        "UPDATE directive SET status = 'answered', answer = ?2, answered_at_ns = ?3 WHERE id = ?1",
        params![id, answer, ctx.now_ns as i64],
    )?;
    crate::tasks::finish_record(conn, ctx, &format!("directive:{id}"))?;
    let who = person_name(conn, &ctx.actor)?.unwrap_or_else(|| "They".into());
    add_task(
        conn,
        ctx,
        &sender,
        &format!("{who} answered: {}. Close it?", first_line(answer)),
        None,
        id,
        node,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("directive.answer")
            .node(node)
            .record(&format!("directive:{id}")),
    )?;
    Ok(())
}

/// The sender (or the owner) closes it; every task about it is done.
pub fn close(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let (sender, _, node, status) = load(conn, id)?;
    if sender != ctx.actor && !crate::ops::has_owner_powers(conn, ctx).unwrap_or(false) {
        return Err(CoreError::Denied("only the sender closes it".into()));
    }
    if status == Status::Closed {
        return Ok(());
    }
    conn.execute(
        "UPDATE directive SET status = 'closed', closed_at_ns = ?2, closed_by = ?3 WHERE id = ?1",
        params![id, ctx.now_ns as i64, ctx.actor],
    )?;
    crate::tasks::finish_record(conn, ctx, &format!("directive:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("directive.close")
            .node(node)
            .record(&format!("directive:{id}")),
    )?;
    Ok(())
}

/// Days an open directive is late today: a due date on a weekend counts from
/// the Monday after.
pub fn days_late(due: &str, today: &str) -> i64 {
    let (Some(mut d), Some(t)) = (localtime::day_number(due), localtime::day_number(today)) else {
        return 0;
    };
    match localtime::weekday(d) {
        5 => d += 2,
        6 => d += 1,
        _ => {}
    }
    (t - d).max(0)
}

/// The recipient's manager in the tree: a location manager at the place (for
/// someone who isn't one), then whoever oversees the place's region or district
/// and the groups above, then whoever oversees its company. Never the
/// recipient or the sender; the owner is the next step, not this one.
pub fn manager_of(
    conn: &Connection,
    node: i64,
    recipient: &str,
    sender: &str,
    now_ns: u64,
) -> CoreResult<Option<String>> {
    let skip = |p: &str| p == recipient || p == sender;
    if let Some(p) = location_manager(conn, node, recipient, &skip, now_ns)? {
        return Ok(Some(p));
    }
    overseer_of(conn, node, &skip, now_ns)
}

fn location_manager(
    conn: &Connection,
    node: i64,
    recipient: &str,
    skip: &dyn Fn(&str) -> bool,
    now_ns: u64,
) -> CoreResult<Option<String>> {
    let here = people_at(conn, node, now_ns)?;
    let recipient_manages = here.iter().any(|(p, role, _)| {
        p == recipient && role == crate::invitations::role_label(Role::LocationManager)
    });
    if !recipient_manages {
        let lm: Vec<String> = conn
            .prepare_cached(
                "SELECT principal FROM access_grant WHERE node_id = ?1 AND role = 'location_manager'
                   AND revoked_at_ns IS NULL AND valid_from_ns <= ?2
                   AND (valid_to_ns IS NULL OR valid_to_ns > ?2) ORDER BY id",
            )?
            .query_map(params![node, now_ns as i64], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if let Some(p) = lm.into_iter().find(|p| !skip(p)) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// The nearest overseer above a place, below the organization: whoever
/// oversees its region or district and the groups above, then its company.
pub fn overseer_of(
    conn: &Connection,
    node: i64,
    skip: &dyn Fn(&str) -> bool,
    now_ns: u64,
) -> CoreResult<Option<String>> {
    let top = root(conn)?;
    let chain = access::ancestors(conn, node)?;
    let at = chain.iter().position(|n| *n == top).unwrap_or(chain.len());
    let groups = chain.iter().skip(at + 1);
    let parents = chain.iter().take(at).skip(1);
    for n in groups.chain(parents) {
        let p: Vec<String> = conn
            .prepare_cached(
                "SELECT principal FROM access_grant WHERE node_id = ?1 AND mode = 'oversee'
                   AND revoked_at_ns IS NULL AND valid_from_ns <= ?2
                   AND (valid_to_ns IS NULL OR valid_to_ns > ?2) ORDER BY id",
            )?
            .query_map(params![n, now_ns as i64], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if let Some(p) = p.into_iter().find(|p| !skip(p)) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

pub(crate) fn owner_of(conn: &Connection, now_ns: u64) -> CoreResult<Option<String>> {
    let top = root(conn)?;
    Ok(conn
        .query_row(
            "SELECT principal FROM access_grant WHERE node_id = ?1 AND role = 'owner'
               AND revoked_at_ns IS NULL AND valid_from_ns <= ?2
               AND (valid_to_ns IS NULL OR valid_to_ns > ?2) ORDER BY id LIMIT 1",
            params![top, now_ns as i64],
            |r| r.get(0),
        )
        .optional()?)
}

/// Sends late open directives up the tree: after 3 days to the manager, after
/// 7 to the owner, each step once. Returns how many moved. Run hourly.
pub fn check(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let today = localtime::local_date(now_ns, &crate::home::org_time_zone(conn)?);
    let rows: Vec<(i64, String, String, i64, String, String, i64)> = conn
        .prepare_cached(
            "SELECT id, sender, recipient, node_id, due_date, text, escalation FROM directive
             WHERE status = 'open' AND escalation < 2 AND due_date < ?1 ORDER BY id",
        )?
        .query_map([&today], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut moved = 0;
    for (id, sender, recipient, node, due, text, level) in rows {
        let late = days_late(&due, &today);
        let (to, new_level) = if late >= TO_OWNER_DAYS {
            (owner_of(conn, now_ns)?, 2)
        } else if late >= TO_MANAGER_DAYS && level < 1 {
            (manager_of(conn, node, &recipient, &sender, now_ns)?, 1)
        } else {
            continue;
        };
        // Nobody to send it to at this step (or it's the sender or recipient):
        // record the step so it isn't retried; the owner is the next one.
        let to = to.filter(|p| *p != recipient);
        conn.execute(
            "UPDATE directive SET escalation = ?2, escalated_to = coalesce(?3, escalated_to)
             WHERE id = ?1",
            params![id, new_level, to],
        )?;
        if let Some(to) = &to {
            if *to != sender || new_level == 2 {
                let who = person_name(conn, &recipient)?.unwrap_or_else(|| "Someone".into());
                add_task(
                    conn,
                    &ctx,
                    to,
                    &format!(
                        "{late} days late: {who} at {}, {}",
                        node_name(conn, node)?,
                        first_line(&text)
                    ),
                    None,
                    id,
                    node,
                )?;
            }
        }
        audit::record(
            conn,
            &ctx,
            &audit::Event::ok("directive.escalate")
                .node(node)
                .record(&format!("directive:{id}"))
                .after(format!("{new_level}|{to:?}").as_bytes()),
        )?;
        moved += 1;
    }
    Ok(moved)
}

/// Directives the caller sent, received or had escalated to them (the owner
/// sees all), newest first; closed ones for 90 days.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Directive>> {
    signed_in(ctx)?;
    let owner = crate::ops::has_owner_powers(conn, ctx).unwrap_or(false);
    let today = localtime::local_date(ctx.now_ns, &crate::home::org_time_zone(conn)?);
    let since = ctx.now_ns.saturating_sub(90 * 86_400 * 1_000_000_000) as i64;
    type RowT = (
        i64,
        String,
        String,
        String,
        i64,
        Option<String>,
        String,
        String,
        String,
        String,
        i64,
        Option<String>,
        i64,
    );
    let rows: Vec<RowT> = conn
        .prepare_cached(
            "SELECT id, kind, sender, recipient, node_id, record, text, due_date, status, answer,
                    escalation, escalated_to, created_at_ns
             FROM directive
             WHERE (?1 OR sender = ?2 OR recipient = ?2 OR escalated_to = ?2)
               AND (status <> 'closed' OR closed_at_ns >= ?3)
             ORDER BY id DESC LIMIT 300",
        )?
        .query_map(params![owner, ctx.actor, since], |r| {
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
                r.get(10)?,
                r.get(11)?,
                r.get(12)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, kind, sender, recipient, node, record, text, due, status, answer, esc, to, at) in rows
    {
        let status = Status::from_key(&status);
        out.push(Directive {
            id,
            kind: Kind::from_key(&kind),
            sender_name: person_name(conn, &sender)?,
            recipient_name: person_name(conn, &recipient)?,
            node_name: node_name(conn, node)?,
            escalated_name: match &to {
                Some(p) => person_name(conn, p)?,
                None => None,
            },
            can_close: status != Status::Closed && (sender == ctx.actor || owner),
            can_answer: status != Status::Closed && recipient == ctx.actor,
            days_late: if status == Status::Open {
                days_late(&due, &today)
            } else {
                0
            },
            sender,
            recipient,
            node_id: node,
            record,
            text,
            due_date: due,
            status,
            answer,
            escalation: esc.clamp(0, 2) as u8,
            escalated_to: to,
            created_at_ns: at as u64,
        });
    }
    Ok(out)
}

/// Open directives for the caller (sent to them or escalated to them), for the
/// Monday digest.
pub fn open_for(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Directive>> {
    Ok(list(conn, ctx)?
        .into_iter()
        .filter(|d| {
            d.status == Status::Open
                && (d.recipient == ctx.actor || d.escalated_to.as_deref() == Some(&ctx.actor))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::cap;
    use crate::fixture::*;
    use crate::org::NodeKind;

    // 2027-11-10 (a Wednesday) 12:00 UTC.
    const WED: u64 = 1_825_848_000 * 1_000_000_000;
    const DAY: u64 = 86_400 * 1_000_000_000;

    fn at(actor: &str, now: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now,
        }
    }

    struct World {
        s: Sample,
        north: i64,
    }

    /// Region North over Location 1 with Lan overseeing it.
    fn world() -> World {
        let s = sample();
        let o = ctx(OWNER);
        let north = crate::groups::create(&s.conn, &o, NodeKind::Region, "North", None).unwrap();
        crate::groups::set_member(&s.conn, &o, s.location_1, Some(north)).unwrap();
        give(
            &s.conn,
            OWNER,
            "lan",
            Role::FinanceController,
            north,
            Mode::Oversee,
        );
        World { s, north }
    }

    fn to_manager(w: &World, by: &str, due: &str) -> CoreResult<i64> {
        send(
            &w.s.conn,
            &at(by, WED),
            &NewDirective {
                kind: Kind::Directive,
                recipient: MANAGER.into(),
                node_id: w.s.location_1,
                record: None,
                text: "Share next month's schedule".into(),
                due_date: due.into(),
            },
        )
    }

    fn open_tasks(s: &Sample, who: &str) -> Vec<String> {
        s.conn
            .prepare(
                "SELECT title FROM task WHERE assignee = ?1 AND done_at_ns IS NULL ORDER BY id",
            )
            .unwrap()
            .query_map([who], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn an_overseer_sends_to_a_manager_under_them_and_it_lands_in_tasks() {
        let w = world();
        let id = to_manager(&w, "lan", "2027-11-18").unwrap();
        let t = open_tasks(&w.s, MANAGER);
        assert!(
            t.iter().any(|x| x.contains("Share next month's schedule")),
            "{t:?}"
        );
        let (_, digest) = crate::digest::compose(&w.s.conn, &at(MANAGER, WED), None).unwrap();
        assert!(digest.contains("Directives for you"), "{digest}");
        assert!(
            digest.contains("Share next month's schedule (due 2027-11-18)"),
            "{digest}"
        );
        let mine = open_for(&w.s.conn, &at(MANAGER, WED)).unwrap();
        assert_eq!(mine.len(), 1);
        assert!(mine[0].can_answer && !mine[0].can_close);
        // Answer, then the sender closes it.
        answer(&w.s.conn, &at(MANAGER, WED), id, "Sent it").unwrap();
        assert!(open_tasks(&w.s, MANAGER).is_empty());
        assert!(open_tasks(&w.s, "lan")
            .iter()
            .any(|x| x.contains("answered")));
        assert!(close(&w.s.conn, &at(MANAGER, WED), id).is_err());
        close(&w.s.conn, &at("lan", WED), id).unwrap();
        assert!(open_tasks(&w.s, "lan").is_empty());
        let d = &list(&w.s.conn, &at("lan", WED)).unwrap()[0];
        assert_eq!(d.status, Status::Closed);
        assert_eq!(d.answer, "Sent it");
    }

    #[test]
    fn sending_outside_the_senders_tree_is_refused() {
        let w = world();
        // Location 2 isn't in Lan's region.
        let r = send(
            &w.s.conn,
            &at("lan", WED),
            &NewDirective {
                kind: Kind::Directive,
                recipient: STAFF.into(),
                node_id: w.s.location_2,
                record: None,
                text: "x".into(),
                due_date: "2027-11-18".into(),
            },
        );
        assert!(matches!(r, Err(CoreError::Denied(_))));
        // A location manager oversees nobody.
        assert!(matches!(
            send(
                &w.s.conn,
                &at(MANAGER, WED),
                &NewDirective {
                    kind: Kind::Directive,
                    recipient: STAFF.into(),
                    node_id: w.s.location_1,
                    record: None,
                    text: "x".into(),
                    due_date: "2027-11-18".into(),
                },
            ),
            Err(CoreError::Denied(_))
        ));
        // Someone who doesn't work at the place.
        assert!(send(
            &w.s.conn,
            &at("lan", WED),
            &NewDirective {
                kind: Kind::Directive,
                recipient: ACCOUNTANT.into(),
                node_id: w.s.location_1,
                record: None,
                text: "x".into(),
                due_date: "2027-11-18".into(),
            },
        )
        .is_err());
        // Lan sees only Location 1's people as recipients; not the region itself.
        let r = recipients(&w.s.conn, &at("lan", WED)).unwrap();
        assert!(!r.is_empty());
        assert!(r.iter().all(|x| x.node_id == w.s.location_1), "{r:?}");
        assert!(r.iter().all(|x| x.node_id != w.north));
    }

    #[test]
    fn a_correction_request_needs_a_record_and_gives_the_overseer_no_edit_rights() {
        let w = world();
        let base = NewDirective {
            kind: Kind::Correction,
            recipient: MANAGER.into(),
            node_id: w.s.location_1,
            record: None,
            text: "Attach the Costco receipt".into(),
            due_date: "2027-11-18".into(),
        };
        assert!(send(&w.s.conn, &at("lan", WED), &base).is_err());
        send(
            &w.s.conn,
            &at("lan", WED),
            &NewDirective {
                record: Some("expense_claim:12".into()),
                ..base
            },
        )
        .unwrap();
        // Still oversee only: no posting, no paying at the place.
        assert!(!access::allows(
            &w.s.conn,
            &at("lan", WED),
            cap::LEDGER_POST,
            w.s.location_1
        ));
        assert!(!access::allows(
            &w.s.conn,
            &at("lan", WED),
            cap::CASH_OPERATE,
            w.s.location_1
        ));
    }

    #[test]
    fn late_ones_go_to_the_region_manager_after_3_days_and_the_owner_after_7() {
        let w = world();
        // The owner sends; Lan is the manager in the tree.
        let id = to_manager(&w, OWNER, "2027-11-12").unwrap(); // a Friday
        assert_eq!(check(&w.s.conn, WED + 4 * DAY).unwrap(), 0, "2 days late");
        assert_eq!(check(&w.s.conn, WED + 5 * DAY).unwrap(), 1, "3 days late");
        assert!(open_tasks(&w.s, "lan")
            .iter()
            .any(|t| t.starts_with("3 days late")));
        assert_eq!(check(&w.s.conn, WED + 6 * DAY).unwrap(), 0, "once per step");
        assert_eq!(check(&w.s.conn, WED + 9 * DAY).unwrap(), 1, "7 days late");
        assert!(open_tasks(&w.s, OWNER)
            .iter()
            .any(|t| t.starts_with("7 days late")));
        let d = list(&w.s.conn, &at(OWNER, WED + 9 * DAY)).unwrap();
        let d = d.iter().find(|d| d.id == id).unwrap();
        assert_eq!(d.escalation, 2);
        assert_eq!(check(&w.s.conn, WED + 20 * DAY).unwrap(), 0);
    }

    #[test]
    fn a_weekend_due_date_counts_from_monday_and_answered_ones_stop() {
        assert_eq!(days_late("2027-11-13", "2027-11-15"), 0); // Saturday, Monday
        assert_eq!(days_late("2027-11-13", "2027-11-18"), 3);
        assert_eq!(days_late("2027-11-12", "2027-11-15"), 3);
        let w = world();
        let id = to_manager(&w, "lan", "2027-11-12").unwrap();
        answer(&w.s.conn, &at(MANAGER, WED), id, "").unwrap();
        assert_eq!(check(&w.s.conn, WED + 20 * DAY).unwrap(), 0);
    }

    #[test]
    fn when_the_manager_is_the_sender_it_goes_to_the_next_one_up() {
        let w = world();
        to_manager(&w, "lan", "2027-11-12").unwrap();
        // 3 days: Lan sent it, so the company's overseer (the controller) gets it.
        check(&w.s.conn, WED + 5 * DAY).unwrap();
        assert!(!open_tasks(&w.s, "lan")
            .iter()
            .any(|t| t.contains("days late")));
        assert!(open_tasks(&w.s, CONTROLLER)
            .iter()
            .any(|t| t.contains("3 days late")));
        check(&w.s.conn, WED + 9 * DAY).unwrap();
        assert!(open_tasks(&w.s, OWNER)
            .iter()
            .any(|t| t.contains("7 days late")));
    }
}
