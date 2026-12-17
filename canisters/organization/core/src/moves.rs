//! Moving a person to another place (#524; mockup board 63; decision 0072).
//!
//! A move closes the person's job at the old place on the day before the first
//! day, opens a linked job at the new place, and moves their access there at
//! the new place's local midnight: the old grant ends and the new one starts at
//! the same instant, so there is never a gap or an overlap. No timer is
//! involved, so nothing can be late. Shifts planned at the old place from the
//! first day are removed and the new manager is asked to schedule the person.
//! Between companies the new company is a new employer: payroll needs the
//! person's ID there, and HR is asked for it and for their private details.
//!
//! Who: anyone with `people.manage` at both places (HR there, the owner).
//! Access moves with the same role only: HR moves Staff and Location manager
//! access, the owner any role they could give. Anything else stays where it is
//! and the owner gets a task, as with a last day (#197). Until the first day the
//! move can be cancelled, which puts the old job and access back.

use crate::access::{self, cap, Mode, Role};
use crate::people::{self, JobInput, RemoteInput};
use crate::{audit, hiring, localtime, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// A move can be scheduled up to this many days ahead.
pub const MAX_DAYS_AHEAD: i64 = 90;
/// Longest reason, kept for HR and the owner only.
pub const MAX_REASON: usize = 300;
/// Roles HR moves with a person without being able to give them (0072).
pub const HR_MOVES: &[Role] = &[Role::Staff, Role::LocationManager];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveInput {
    /// The current job being moved.
    pub job_id: i64,
    pub company_id: i64,
    pub location_id: Option<i64>,
    /// First day at the new place (YYYY-MM-DD, the new place's calendar).
    pub first_day: String,
    /// `None` keeps the current title.
    pub job_title_id: Option<i64>,
    /// `None` leaves the new job without a manager.
    pub manager_id: Option<i64>,
    pub reason: Option<String>,
}

/// What a move will do, shown before it is saved and by Ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovePlan {
    pub person_id: i64,
    pub from_place: i64,
    pub to_place: i64,
    pub last_day: String,
    pub first_day: String,
    /// When access switches: local midnight starting the first day, or now.
    pub moves_at_ns: u64,
    pub time_zone: String,
    /// Another company: a new employer for payroll.
    pub new_employer: bool,
    /// Access that moves with the person, by role key.
    pub access_moving: Vec<String>,
    /// Access at the old place the caller can't move; the owner gets a task.
    pub access_left: Vec<String>,
    /// Shifts at the old place on or after the first day, removed by the move.
    pub shifts_removed: u32,
    /// Claims waiting at the old place; they stay with its reviewers.
    pub claims_waiting: u32,
    /// The old job's manager, who stops seeing the person in their team.
    pub old_manager_id: Option<i64>,
    /// Items the person holds at the old place (#586): hand them back or give
    /// them to someone else on the person's page.
    pub items_held: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub id: i64,
    pub person_id: i64,
    pub from_job_id: i64,
    /// `None` once cancelled.
    pub to_job_id: Option<i64>,
    pub from_place: i64,
    pub to_place: i64,
    pub first_day: String,
    pub moves_at_ns: u64,
    /// Only for HR and the owner (`people.manage` at either place).
    pub reason: Option<String>,
    pub cancelled: bool,
    /// Not cancelled and the first day hasn't come.
    pub can_cancel: bool,
    pub recorded_by: String,
    pub recorded_at_ns: u64,
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor.is_empty() || ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

struct OldGrant {
    id: i64,
    principal: String,
    role: Option<Role>,
    role_key: String,
    mode: String,
    valid_from_ns: u64,
    valid_to_ns: Option<u64>,
    custom_role_id: Option<i64>,
}

struct Planned {
    plan: MovePlan,
    job: people::Job,
    moving: Vec<OldGrant>,
    left: Vec<OldGrant>,
}

/// May the caller move this grant with the person? Never Owner or Admin
/// access; HR moves Staff and Location manager access as it is (0072); anyone
/// else, the owner included, moves only a role they could give there now.
fn may_move(conn: &Connection, ctx: &Ctx, g: &OldGrant, to_place: i64) -> CoreResult<bool> {
    let Some(role) = g.role else { return Ok(false) };
    if matches!(role, Role::Owner | Role::Admin) || g.valid_from_ns > ctx.now_ns {
        // Access that hasn't started yet is left to the owner, so a move never
        // shortens or stretches a wait (0003 #9, 0028 #2).
        return Ok(false);
    }
    if HR_MOVES.contains(&role) && g.custom_role_id.is_none() && g.mode == Mode::Operate.key() {
        return Ok(true); // `people.manage` at both places is already checked.
    }
    let owner = hiring::is_owner(conn, ctx)?;
    Ok(owner
        && access::check_delegation(conn, ctx, role, to_place).is_ok()
        && access::check_admin_rule(conn, ctx, role).is_ok()
        && !access::is_delayed(role))
}

fn plan(conn: &Connection, ctx: &Ctx, m: &MoveInput) -> CoreResult<Planned> {
    signed_in(ctx)?;
    let utc_today = people::date_at(ctx.now_ns);
    let job = people::job(conn, m.job_id, &utc_today)?;
    if job.end_date.is_some() {
        return Err(invalid(
            "this job already has a last day; add a job at the new place instead",
        ));
    }
    let from_place = job.place();
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, from_place)?;
    let to_place = people::check_place(conn, m.company_id, m.location_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, to_place)?;
    if to_place == from_place {
        return Err(invalid("they already work there; pick another place"));
    }
    let who = hiring::access_principals(conn, job.person_id)?;
    if who.contains(&ctx.actor) {
        return Err(CoreError::Denied("someone else moves you".into()));
    }
    // The new place's calendar decides the day and the midnight, or the
    // person's own zone for a remote job.
    let tz = match &job.remote {
        Some(r) => r.time_zone.clone(),
        None => org::get(conn, to_place)?.time_zone,
    };
    let first_day = m.first_day.trim().to_string();
    let first =
        localtime::day_number(&first_day).ok_or_else(|| invalid("the first day is YYYY-MM-DD"))?;
    let local_today = localtime::local_date(ctx.now_ns, &tz);
    let today = localtime::day_number(&local_today).unwrap_or(first);
    if first < today {
        return Err(invalid("the first day can't be in the past"));
    }
    if first > today + MAX_DAYS_AHEAD {
        return Err(invalid(format!(
            "the first day can be up to {MAX_DAYS_AHEAD} days ahead"
        )));
    }
    if localtime::day_number(&job.start_date).is_some_and(|s| first <= s) {
        return Err(invalid(
            "the job hasn't started by then; change its start instead",
        ));
    }
    let last_day = localtime::add_days(&first_day, -1).ok_or_else(|| invalid("bad date"))?;
    let moves_at_ns = hiring::local_midnight_ns(&first_day, &tz)?.max(ctx.now_ns);
    let new_employer = m.company_id != job.company_id;

    let mut moving = Vec::new();
    let mut left = Vec::new();
    for p in &who {
        let mut stmt = conn.prepare_cached(
            "SELECT id, principal, role, mode, valid_from_ns, valid_to_ns, custom_role_id
             FROM access_grant
             WHERE principal = ?1 AND node_id = ?2 AND revoked_at_ns IS NULL
               AND (valid_to_ns IS NULL OR valid_to_ns > ?3)
             ORDER BY id",
        )?;
        let rows = stmt.query_map(rusqlite::params![p, from_place, moves_at_ns as i64], |r| {
            let role_key: String = r.get(2)?;
            Ok(OldGrant {
                id: r.get(0)?,
                principal: r.get(1)?,
                role: Role::from_key(&role_key),
                role_key,
                mode: r.get(3)?,
                valid_from_ns: r.get::<_, i64>(4)? as u64,
                valid_to_ns: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                custom_role_id: r.get(6)?,
            })
        })?;
        for g in rows {
            let g = g?;
            if may_move(conn, ctx, &g, to_place)? {
                moving.push(g);
            } else {
                left.push(g);
            }
        }
    }
    let shifts_removed: i64 = conn.query_row(
        "SELECT COUNT(*) FROM shift WHERE person_id = ?1 AND place_id = ?2 AND day >= ?3",
        rusqlite::params![job.person_id, from_place, first_day],
        |r| r.get(0),
    )?;
    let claims_waiting: i64 = conn.query_row(
        "SELECT COUNT(*) FROM claim WHERE person_id = ?1 AND location_id IS ?2 AND status = 'submitted'",
        rusqlite::params![job.person_id, job.location_id],
        |r| r.get(0),
    )?;
    let plan = MovePlan {
        person_id: job.person_id,
        from_place,
        to_place,
        last_day,
        first_day,
        moves_at_ns,
        time_zone: tz,
        new_employer,
        access_moving: moving.iter().map(|g| g.role_key.clone()).collect(),
        access_left: left.iter().map(|g| g.role_key.clone()).collect(),
        shifts_removed: shifts_removed as u32,
        claims_waiting: claims_waiting as u32,
        old_manager_id: job.manager_id,
        items_held: if from_place == to_place {
            Vec::new()
        } else {
            crate::holdings::held_at(conn, job.person_id, from_place)?
        },
    };
    Ok(Planned {
        plan,
        job,
        moving,
        left,
    })
}

/// What a move would do, without changing anything.
pub fn preview(conn: &Connection, ctx: &Ctx, m: &MoveInput) -> CoreResult<MovePlan> {
    plan(conn, ctx, m).map(|p| p.plan)
}

fn reason(r: &Option<String>) -> CoreResult<Option<String>> {
    match r.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) if t.chars().count() > MAX_REASON => Err(invalid(format!(
            "keep the reason to {MAX_REASON} characters"
        ))),
        Some(t) => Ok(Some(t.to_string())),
    }
}

fn principal_of_person(conn: &Connection, id: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row("SELECT principal FROM person WHERE id = ?1", [id], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten()
        .filter(|p| !p.is_empty()))
}

fn email_of(conn: &Connection, id: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row("SELECT work_email FROM person WHERE id = ?1", [id], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten())
}

fn name_of(conn: &Connection, id: i64) -> CoreResult<String> {
    Ok(conn
        .query_row("SELECT display_name FROM person WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_default())
}

/// Moves a person: returns the move's id. One transaction, like every call.
pub fn move_person(conn: &Connection, ctx: &Ctx, m: &MoveInput) -> CoreResult<i64> {
    let reason = reason(&m.reason)?;
    let Planned {
        plan,
        job,
        moving,
        left,
    } = plan(conn, ctx, m)?;
    let remote = job.remote.as_ref().map(|r| RemoteInput {
        state: r.state.clone(),
        time_zone: Some(r.time_zone.clone()),
    });
    // The old job ends the day before; the new one starts on the first day.
    people::save_job(
        conn,
        ctx,
        &JobInput {
            id: Some(job.id),
            person_id: job.person_id,
            company_id: job.company_id,
            location_id: job.location_id,
            job_title_id: job.job_title_id,
            manager_id: job.manager_id,
            start_date: job.start_date.clone(),
            end_date: Some(plan.last_day.clone()),
            pay_type: job.pay_type,
            remote: remote.clone(),
        },
    )?;
    let to_job = people::save_job(
        conn,
        ctx,
        &JobInput {
            id: None,
            person_id: job.person_id,
            company_id: m.company_id,
            location_id: m.location_id,
            job_title_id: m.job_title_id.or(job.job_title_id),
            manager_id: m.manager_id,
            start_date: plan.first_day.clone(),
            end_date: None,
            pay_type: job.pay_type,
            remote,
        },
    )?;
    conn.execute(
        "INSERT INTO job_move (person_id, from_job_id, to_job_id, from_place_id, to_place_id,
             first_day, moves_at_ns, reason, recorded_by, recorded_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        rusqlite::params![
            plan.person_id,
            job.id,
            to_job,
            plan.from_place,
            plan.to_place,
            plan.first_day,
            plan.moves_at_ns as i64,
            reason,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let move_id = conn.last_insert_rowid();

    // Access: the old grant ends and the new one starts at the same instant.
    let by_owner = hiring::is_owner(conn, ctx)?;
    for g in &moving {
        conn.execute(
            "UPDATE access_grant SET valid_to_ns = ?2 WHERE id = ?1",
            (g.id, plan.moves_at_ns as i64),
        )?;
        conn.execute(
            "INSERT INTO access_grant
                 (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by,
                  created_at_ns, custom_role_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            rusqlite::params![
                &g.principal,
                &g.role_key,
                plan.to_place,
                &g.mode,
                plan.moves_at_ns.max(g.valid_from_ns) as i64,
                g.valid_to_ns.map(|v| v as i64),
                &ctx.actor,
                ctx.now_ns as i64,
                g.custom_role_id
            ],
        )?;
        let new_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO job_move_grant (move_id, old_grant_id, old_valid_to_ns, new_grant_id)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![move_id, g.id, g.valid_to_ns.map(|v| v as i64), new_id],
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("access.grant.moved")
                .node(plan.to_place)
                .record(&format!("grant:{new_id}"))
                .before(format!("grant:{}|{}", g.id, plan.from_place).as_bytes())
                .after(
                    format!(
                        "{}|{}|{}|{}|from:{}",
                        g.principal, g.role_key, plan.to_place, g.mode, plan.moves_at_ns
                    )
                    .as_bytes(),
                ),
        )?;
    }
    let person_name = name_of(conn, plan.person_id)?;
    let from_name = org::get(conn, plan.from_place)?.name;
    let to_name = org::get(conn, plan.to_place)?.name;
    if !moving.is_empty() && !by_owner {
        // The owner hears about access someone else moves, like any grant (0003 #9).
        crate::email::notify_owner(
            conn,
            ctx,
            "Access moved with a person",
            &format!(
                "{} moved {person_name} from {from_name} to {to_name} from {}. Their {} access \
                 moves there at midnight. If you didn't expect this, cancel the move on their \
                 page before then.",
                ctx.actor,
                plan.first_day,
                plan.access_moving.join(", ")
            ),
        )?;
    }
    if !left.is_empty() {
        crate::email::notify_owner(
            conn,
            ctx,
            "A moved person still has access at their old place",
            &format!(
                "{person_name} moves from {from_name} to {to_name} on {}. {} of their grants \
                 at {from_name} weren't moved. Review them in Admin, Access.",
                plan.first_day,
                left.len()
            ),
        )?;
        for o in owners(conn, ctx.now_ns)? {
            crate::tasks::assign(
                conn,
                ctx,
                &o,
                &format!("Review {person_name}'s access at {from_name}"),
                &format!("job_move:{move_id}"),
                Some(plan.from_place),
                Some(&plan.last_day),
            )?;
        }
    }

    // Shifts at the old place from the first day are no longer hers to work.
    conn.execute(
        "DELETE FROM shift WHERE person_id = ?1 AND place_id = ?2 AND day >= ?3",
        rusqlite::params![plan.person_id, plan.from_place, plan.first_day],
    )?;
    let new_manager = match m.manager_id {
        Some(id) => principal_of_person(conn, id)?,
        None => None,
    };
    if let Some(mgr) = &new_manager {
        crate::tasks::assign(
            conn,
            ctx,
            mgr,
            &format!("Schedule {person_name} at {to_name}"),
            &format!("job_move:{move_id}"),
            Some(plan.to_place),
            Some(&plan.first_day),
        )?;
    }
    if plan.new_employer {
        // Payroll at the new company needs their ID, and their private details
        // are sealed per company, so HR adds both there (payroll-notes, #78).
        crate::tasks::assign(
            conn,
            ctx,
            &ctx.actor,
            &format!("Add {person_name}'s payroll ID and private details at {to_name}"),
            &format!("job_move:{move_id}"),
            Some(plan.to_place),
            Some(&plan.first_day),
        )?;
    }

    // Tell the person and both managers.
    let mut told = Vec::new();
    for id in [Some(plan.person_id), plan.old_manager_id, m.manager_id]
        .into_iter()
        .flatten()
    {
        if let Some(addr) = email_of(conn, id)? {
            if told.contains(&addr) {
                continue;
            }
            let text = if id == plan.person_id {
                format!(
                    "Hi {person_name}, from {} you work at {to_name}. Your last day at \
                     {from_name} is {}. From then you clock in at {to_name} in Business OS.",
                    plan.first_day, plan.last_day
                )
            } else {
                format!(
                    "{person_name} moves from {from_name} to {to_name}. Their last day at \
                     {from_name} is {} and their first day at {to_name} is {}.",
                    plan.last_day, plan.first_day
                )
            };
            crate::email::enqueue(
                conn,
                ctx,
                "people.move",
                &addr,
                &format!("{person_name} moves to {to_name} on {}", plan.first_day),
                &text,
                None,
            )?;
            told.push(addr);
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.move")
            .node(plan.to_place)
            .record(&format!("person:{}", plan.person_id))
            .before(format!("job:{}|{}", job.id, plan.from_place).as_bytes())
            .after(format!("job:{to_job}|{}|{}", plan.to_place, plan.first_day).as_bytes()),
    )?;
    Ok(move_id)
}

fn owners(conn: &Connection, now_ns: u64) -> CoreResult<Vec<String>> {
    Ok(conn
        .prepare(
            "SELECT DISTINCT principal FROM access_grant
             WHERE role = 'owner' AND revoked_at_ns IS NULL AND valid_from_ns <= ?1
               AND (valid_to_ns IS NULL OR valid_to_ns > ?1)",
        )?
        .query_map([now_ns as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

const MOVE_SELECT: &str =
    "SELECT id, person_id, from_job_id, to_job_id, from_place_id, to_place_id,
        first_day, moves_at_ns, reason, cancelled_at_ns, recorded_by, recorded_at_ns FROM job_move";

fn row_to_move(r: &rusqlite::Row<'_>, now_ns: u64) -> rusqlite::Result<Move> {
    let moves_at_ns = r.get::<_, i64>(7)? as u64;
    let cancelled = r.get::<_, Option<i64>>(9)?.is_some();
    Ok(Move {
        id: r.get(0)?,
        person_id: r.get(1)?,
        from_job_id: r.get(2)?,
        to_job_id: r.get(3)?,
        from_place: r.get(4)?,
        to_place: r.get(5)?,
        first_day: r.get(6)?,
        moves_at_ns,
        reason: r.get(8)?,
        cancelled,
        can_cancel: !cancelled && now_ns < moves_at_ns,
        recorded_by: r.get(10)?,
        recorded_at_ns: r.get::<_, i64>(11)? as u64,
    })
}

/// A person's moves, newest first: for anyone who may read people at either
/// place. The reason is only for those who manage people there.
pub fn list(conn: &Connection, ctx: &Ctx, person_id: i64) -> CoreResult<Vec<Move>> {
    signed_in(ctx)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{MOVE_SELECT} WHERE person_id = ?1 ORDER BY id DESC LIMIT 100"
    ))?;
    let rows = stmt
        .query_map([person_id], |r| row_to_move(r, ctx.now_ns))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for mut mv in rows {
        let sees = access::allows(conn, ctx, cap::PEOPLE_READ, mv.from_place)
            || access::allows(conn, ctx, cap::PEOPLE_READ, mv.to_place);
        if !sees {
            continue;
        }
        let manages = access::allows(conn, ctx, cap::PEOPLE_MANAGE, mv.from_place)
            || access::allows(conn, ctx, cap::PEOPLE_MANAGE, mv.to_place);
        if !manages {
            mv.reason = None;
            mv.can_cancel = false;
        }
        out.push(mv);
    }
    Ok(out)
}

/// Cancels a move before its first day: the old job and access come back, the
/// new job and access go. Removed shifts aren't put back.
pub fn cancel(conn: &Connection, ctx: &Ctx, move_id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let mv = conn
        .query_row(&format!("{MOVE_SELECT} WHERE id = ?1"), [move_id], |r| {
            row_to_move(r, ctx.now_ns)
        })
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("move {move_id}")))?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, mv.from_place)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, mv.to_place)?;
    if mv.cancelled {
        return Err(invalid("this move was already cancelled"));
    }
    if ctx.now_ns >= mv.moves_at_ns {
        return Err(invalid(
            "the move has happened; move them back with a new move",
        ));
    }
    if hiring::access_principals(conn, mv.person_id)?.contains(&ctx.actor) {
        return Err(CoreError::Denied("someone else changes your move".into()));
    }
    let grants: Vec<(i64, Option<i64>, i64)> = conn
        .prepare(
            "SELECT old_grant_id, old_valid_to_ns, new_grant_id FROM job_move_grant WHERE move_id = ?1",
        )?
        .query_map([move_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (old, old_to, new) in grants {
        conn.execute(
            "UPDATE access_grant SET valid_to_ns = ?2 WHERE id = ?1 AND revoked_at_ns IS NULL",
            rusqlite::params![old, old_to],
        )?;
        conn.execute(
            "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3
             WHERE id = ?1 AND revoked_at_ns IS NULL",
            rusqlite::params![new, ctx.now_ns as i64, &ctx.actor],
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("access.grant.move_cancelled")
                .node(mv.to_place)
                .record(&format!("grant:{new}")),
        )?;
    }
    conn.execute(
        "UPDATE job_move SET to_job_id = NULL, cancelled_by = ?2, cancelled_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![move_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    if let Some(to_job) = mv.to_job_id {
        conn.execute("DELETE FROM job WHERE id = ?1", [to_job])?;
    }
    conn.execute(
        "UPDATE job SET end_date = NULL, updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![mv.from_job_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    crate::tasks::finish_record(conn, ctx, &format!("job_move:{move_id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.move_cancel")
            .node(mv.from_place)
            .record(&format!("person:{}", mv.person_id))
            .after(format!("move:{move_id}").as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
