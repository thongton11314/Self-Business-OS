//! Joining and leaving progress (#590, decision 0075, boards 89 to 91).
//!
//! One read that lays out, for everyone joining or leaving, the steps the app
//! already runs (#77): the hire request and its approval, the invite, opening
//! it, being let in, a confirmed email, the onboarding checklist and the local
//! midnight access starts; and for a leaver, the last day, cancelled invites,
//! the midnight access ends, roles the recorder couldn't end and the
//! offboarding checklist. Each step says whether it is done, waiting, late or
//! scheduled, and who it waits on. Nothing here writes: the actions on each step
//! are today's own guarded calls (set_hr_task, let_in, the access review).
//!
//! The page, its endpoint and the Ask tool all use [`progress`].

use crate::access::{self, cap};
use crate::hiring::{access_principals, local_midnight_ns};
use crate::{org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// How long a finished hire or leaver stays on the page.
pub const FINISHED_DAYS: u64 = 30;
/// An unopened invite this close to its expiry is late.
pub const INVITE_LATE_NS: u64 = 24 * 3_600_000_000_000;
const DAY_NS: u64 = 24 * 3_600_000_000_000;
/// The most hire requests and last days looked at (newest first).
const SCAN: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Joining,
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    /// Next up, or running alongside: someone has to act.
    Waiting,
    /// Past its date, or about to fail (an invite expiring within a day).
    Late,
    /// Happens by itself at `at_ns`.
    Scheduled,
    NotStarted,
    /// Not needed any more (a turned-down or cancelled hire).
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsOn {
    /// The person joining or leaving.
    Person,
    /// Their manager, or whoever asked for the hire.
    Manager,
    /// HR, who approve hires within the title's range.
    Hr,
    Owner,
    /// The app does it on its own.
    App,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// What the step is, for the screen to word: `hire_requested`,
    /// `hire_approved`, `invite_sent`, `invite_opened`, `let_in`,
    /// `email_confirmed`, `checklist`, `access_starts`, `last_day`,
    /// `invites_cancelled`, `access_ends`, `roles_left`.
    pub key: String,
    pub state: State,
    pub waits_on: WaitsOn,
    /// The name of who did it or who it waits on, when one person.
    pub who: Option<String>,
    /// When it was done, or when it happens.
    pub at_ns: Option<u64>,
    /// When it must be done by (an invite's expiry).
    pub due_ns: Option<u64>,
    /// A checklist item's id and words.
    pub task_id: Option<i64>,
    pub item: Option<String>,
    /// How many (roles left for the owner, shifts removed).
    pub count: u32,
    /// A checklist item's local due date (#591).
    pub due_date: Option<String>,
    /// Ticking it sends it to HR for review.
    pub needs_review: bool,
    /// Ticked and waiting for review.
    pub submitted: bool,
    pub skip_reason: Option<String>,
    /// The final pay rule to show: `tx_resigned`, `tx_let_go`, `tx_unsure`,
    /// `check_state` (see [`crate::hr_checklist::final_pay_rule`]).
    pub rule: Option<String>,
    /// A held item's hand-back row (#586): the holding, the item's kind and,
    /// once closed, `returned`, `not_returned` or `written_off`.
    pub holding_id: Option<i64>,
    pub item_kind: Option<String>,
    pub outcome: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Something is late.
    Stuck,
    /// Next step waits on someone.
    Waiting,
    /// Only dated steps are left.
    OnTrack,
    Done,
    /// A hire turned down or cancelled.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub kind: Kind,
    /// The hire request, for someone joining.
    pub hire_id: Option<i64>,
    /// None until a hire is approved.
    pub person_id: Option<i64>,
    pub name: String,
    pub place_id: i64,
    pub place: String,
    pub job_title: Option<String>,
    /// Start date or last day, YYYY-MM-DD.
    pub date: String,
    pub steps: Vec<Step>,
    pub status: Status,
    /// The step to show as "next", if any is left.
    pub next: Option<usize>,
    pub finished_at_ns: Option<u64>,
}

impl Pipeline {
    pub fn done_count(&self) -> usize {
        self.steps.iter().filter(|s| s.state == State::Done).count()
    }
}

fn step(key: &str, state: State, waits_on: WaitsOn) -> Step {
    Step {
        key: key.into(),
        state,
        waits_on,
        who: None,
        at_ns: None,
        due_ns: None,
        task_id: None,
        item: None,
        count: 0,
        due_date: None,
        needs_review: false,
        submitted: false,
        skip_reason: None,
        rule: None,
        holding_id: None,
        item_kind: None,
        outcome: None,
    }
}

fn name_of(conn: &Connection, principal: &str) -> CoreResult<String> {
    crate::handover::name_of(conn, principal)
}

fn place_name(conn: &Connection, id: i64) -> CoreResult<(String, String)> {
    let n = org::get(conn, id)?;
    Ok((n.name, n.time_zone))
}

fn title_name(conn: &Connection, id: Option<i64>) -> CoreResult<Option<String>> {
    let Some(id) = id else { return Ok(None) };
    Ok(conn
        .query_row("SELECT name FROM job_title WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

fn manager_name(conn: &Connection, job: Option<i64>) -> CoreResult<Option<String>> {
    let Some(job) = job else { return Ok(None) };
    Ok(conn
        .query_row(
            "SELECT m.display_name FROM job j JOIN person m ON m.id = j.manager_id WHERE j.id = ?1",
            [job],
            |r| r.get(0),
        )
        .optional()?)
}

struct Task {
    id: i64,
    item: String,
    by_person: bool,
    done_by: Option<String>,
    done_at_ns: Option<u64>,
    owner_role: Option<String>,
    due_offset_days: Option<i64>,
    needs_review: bool,
    submitted: bool,
    skip_reason: Option<String>,
    tag: Option<String>,
}

fn tasks(conn: &Connection, person: i64, kind: &str) -> CoreResult<Vec<Task>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, item, by_new_hire, done_by, done_at_ns, owner_role, due_offset_days,
                needs_review, submitted_by IS NOT NULL, skip_reason, tag
         FROM hr_task WHERE person_id = ?1 AND kind = ?2 ORDER BY position, id",
    )?;
    let rows = stmt
        .query_map((person, kind), |r| {
            Ok(Task {
                id: r.get(0)?,
                item: r.get(1)?,
                by_person: r.get::<_, i64>(2)? != 0,
                done_by: r.get(3)?,
                done_at_ns: r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                owner_role: r.get(5)?,
                due_offset_days: r.get(6)?,
                needs_review: r.get::<_, i64>(7)? != 0,
                submitted: r.get(8)?,
                skip_reason: r.get(9)?,
                tag: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Where a checklist item sits: the anchor date, the place and its time zone.
struct Ctx2<'a> {
    date: &'a str,
    place: i64,
    tz: &'a str,
    person: i64,
    now: u64,
}

fn checklist(
    conn: &Connection,
    t: &Task,
    other: WaitsOn,
    other_name: &Option<String>,
    at: &Ctx2<'_>,
) -> CoreResult<Step> {
    let waits_on = match t.owner_role.as_deref() {
        _ if t.submitted => WaitsOn::Hr,
        Some("new_hire") => WaitsOn::Person,
        Some("hr_manager") => WaitsOn::Hr,
        Some("owner") => WaitsOn::Owner,
        Some(_) => WaitsOn::Manager,
        None if t.by_person => WaitsOn::Person,
        None => other,
    };
    let due = crate::hr_checklist::due_date(at.date, t.due_offset_days);
    let late_at = match &due {
        Some(d) => crate::hr_checklist::late_at_ns(d, at.tz)?,
        None => None,
    };
    let state = if t.done_at_ns.is_some() {
        State::Done
    } else if t.skip_reason.is_some() {
        State::Skipped
    } else if late_at.is_some_and(|l| at.now >= l) {
        State::Late
    } else {
        State::NotStarted
    };
    let mut s = step("checklist", state, waits_on);
    s.task_id = Some(t.id);
    s.item = Some(t.item.clone());
    s.at_ns = t.done_at_ns;
    s.due_ns = late_at;
    s.due_date = due;
    s.needs_review = t.needs_review;
    s.submitted = t.submitted && t.done_at_ns.is_none();
    s.skip_reason = t.skip_reason.clone();
    s.who = match &t.done_by {
        Some(p) => Some(name_of(conn, p)?),
        None if t.submitted || t.owner_role.as_deref().is_some_and(|r| r != "new_hire") => {
            let role = if t.submitted {
                Some("hr_manager")
            } else {
                t.owner_role.as_deref()
            };
            match crate::hr_checklist::holders(conn, at.person, role, at.place, at.now)?.first() {
                Some(p) => Some(name_of(conn, p)?),
                None => None,
            }
        }
        None if !t.by_person => other_name.clone(),
        None => None,
    };
    Ok(s)
}

/// Marks the first open step as waiting, works out the status, and when it all
/// finished.
fn finish(mut p: Pipeline, now_ns: u64) -> Pipeline {
    if p.status == Status::Cancelled {
        p.next = None;
        return p;
    }
    let open = |s: &Step| matches!(s.state, State::Waiting | State::Late | State::NotStarted);
    p.next = p.steps.iter().position(open);
    if let Some(i) = p.next {
        if p.steps[i].state == State::NotStarted {
            p.steps[i].state = State::Waiting;
        }
        // Checklist items run side by side: once the list is reached, each open
        // item waits on its owner.
        if p.steps[i].key == "checklist" {
            for s in p.steps.iter_mut().skip(i) {
                if s.key == "checklist" && s.state == State::NotStarted {
                    s.state = State::Waiting;
                }
            }
        }
    }
    p.status = if p.steps.iter().any(|s| s.state == State::Late) {
        Status::Stuck
    } else if p.steps.iter().any(|s| s.state == State::Waiting) {
        Status::Waiting
    } else if p
        .steps
        .iter()
        .any(|s| !matches!(s.state, State::Done | State::Skipped))
    {
        Status::OnTrack
    } else {
        Status::Done
    };
    if p.status == Status::Done {
        p.finished_at_ns = p
            .steps
            .iter()
            .filter_map(|s| s.at_ns)
            .max()
            .or(Some(now_ns));
        p.next = None;
    }
    p
}

struct Hire {
    id: i64,
    company: i64,
    location: Option<i64>,
    person: Option<i64>,
    name: String,
    email: bool,
    title: Option<i64>,
    needs_owner: bool,
    start: String,
    status: String,
    requested_by: String,
    requested_at: u64,
    decided_by: Option<String>,
    decided_at: Option<u64>,
    invite: Option<i64>,
    job: Option<i64>,
}

fn joining(conn: &Connection, h: &Hire, now: u64) -> CoreResult<Pipeline> {
    let place = h.location.unwrap_or(h.company);
    let (place_name, tz) = place_name(conn, place)?;
    let manager = manager_name(conn, h.job)?;
    let requester = name_of(conn, &h.requested_by)?;
    let mut steps = Vec::new();

    let mut s = step("hire_requested", State::Done, WaitsOn::Manager);
    s.who = Some(requester.clone());
    s.at_ns = Some(h.requested_at);
    steps.push(s);

    let approver = if h.needs_owner {
        WaitsOn::Owner
    } else {
        WaitsOn::Hr
    };
    let cancelled = matches!(h.status.as_str(), "rejected" | "cancelled");
    let mut s = step(
        "hire_approved",
        match h.status.as_str() {
            "approved" => State::Done,
            "submitted" => State::NotStarted,
            _ => State::Skipped,
        },
        approver,
    );
    if let Some(d) = &h.decided_by {
        s.who = Some(name_of(conn, d)?);
    }
    s.at_ns = h.decided_at;
    steps.push(s);

    // The invite and the sign-in behind it.
    type Inv = (
        String,
        u64,
        u64,
        String,
        Option<String>,
        Option<String>,
        Option<u64>,
        Option<String>,
        Option<u64>,
    );
    let inv: Option<Inv> = match h.invite {
        None => None,
        Some(i) => conn
            .query_row(
                "SELECT status, created_at_ns, expires_at_ns, created_by, approved_by,
                        joined_by, joined_at_ns, redeemed_by, redeemed_at_ns
                 FROM staff_invite WHERE id = ?1",
                [i],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get::<_, i64>(1)? as u64,
                        r.get::<_, i64>(2)? as u64,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                        r.get(7)?,
                        r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
                    ))
                },
            )
            .optional()?,
    };
    let skip = |k: &str, w| {
        step(
            k,
            if cancelled {
                State::Skipped
            } else {
                State::NotStarted
            },
            w,
        )
    };
    let mut signed_in: Option<String> = None;
    match &inv {
        None => {
            steps.push(skip("invite_sent", WaitsOn::App));
            steps.push(skip("invite_opened", WaitsOn::Person));
            steps.push(skip("let_in", WaitsOn::Manager));
        }
        Some((
            status,
            created,
            expires,
            created_by,
            approved_by,
            joined_by,
            joined_at,
            redeemed_by,
            redeemed_at,
        )) => {
            let mut s = step("invite_sent", State::Done, WaitsOn::App);
            s.at_ns = Some(*created);
            s.count = h.email as u32;
            steps.push(s);

            let opened = redeemed_at.or(*joined_at);
            let mut s = step("invite_opened", State::NotStarted, WaitsOn::Person);
            s.who = Some(h.name.clone());
            s.due_ns = Some(*expires);
            if let Some(at) = opened {
                s.state = State::Done;
                s.at_ns = Some(at);
            } else if status == "revoked" || now + INVITE_LATE_NS >= *expires {
                s.state = State::Late;
            }
            steps.push(s);

            let letter = approved_by.as_deref().unwrap_or(created_by);
            let mut s = step("let_in", State::NotStarted, WaitsOn::Manager);
            s.who = Some(name_of(conn, letter)?);
            if let Some(at) = redeemed_at {
                s.state = State::Done;
                s.at_ns = Some(*at);
            }
            steps.push(s);
            signed_in = redeemed_by.clone().or_else(|| joined_by.clone());
        }
    }

    // A confirmed email belongs to the sign-in (0042).
    let mut s = skip("email_confirmed", WaitsOn::Person);
    s.who = Some(h.name.clone());
    if let Some(p) = &signed_in {
        let at: Option<i64> = conn
            .query_row(
                "SELECT MAX(confirmed_at_ns) FROM email_confirmation WHERE principal = ?1",
                [p],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(at) = at {
            s.state = State::Done;
            s.at_ns = Some(at as u64);
        }
    }
    steps.push(s);

    if let Some(person) = h.person {
        let at = Ctx2 {
            date: &h.start,
            place,
            tz: &tz,
            person,
            now,
        };
        for t in tasks(conn, person, "onboarding")? {
            let mut c = checklist(
                conn,
                &t,
                WaitsOn::Manager,
                &manager.clone().or(Some(requester.clone())),
                &at,
            )?;
            if cancelled && c.state != State::Done {
                c.state = State::Skipped;
            }
            steps.push(c);
        }
    }

    // Items handed over (#586): keys, cards, uniforms. Skipped at a place
    // that keeps no items.
    let mut s = skip("items_handed", WaitsOn::Manager);
    s.who = manager.clone().or(Some(requester.clone()));
    if let Some(person) = h.person {
        let (n, first): (u32, Option<i64>) = conn.query_row(
            "SELECT COUNT(*), MIN(given_at_ns) FROM holding WHERE person_id = ?1",
            [person],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let kept: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM held_item WHERE place_id = ?1 AND archived = 0)",
            [place],
            |r| r.get(0),
        )?;
        s.count = n;
        if n > 0 {
            s.state = State::Done;
            s.at_ns = first.map(|v| v as u64);
        } else if !kept {
            s.state = State::Skipped;
        }
    }
    steps.push(s);

    // Licenses the title requires, added and checked by HR (#587).
    if let Some((needed, checked, at)) =
        crate::licenses::hire_status(conn, h.person, h.company, h.title)?
    {
        let mut s = skip("license", WaitsOn::Hr);
        s.count = needed - checked;
        if checked >= needed {
            s.state = State::Done;
            s.at_ns = at;
        }
        steps.push(s);
    }

    // Documents to sign or upload (#588): the hire signs on the phone; an
    // upload counts once HR reviews it.
    if let Some((needed, done, at)) = crate::hr_docs::hire_status(conn, h.person, h.company, now)? {
        let mut s = skip("documents", WaitsOn::Person);
        s.count = needed - done;
        if done >= needed {
            s.state = State::Done;
            s.at_ns = at;
        }
        steps.push(s);
    }

    // Payroll ID added: HR (or the owner) types the provider's employee ID.
    let mut s = skip("payroll_id", WaitsOn::Hr);
    if let Some(person) = h.person {
        let at: Option<i64> = conn
            .query_row(
                "SELECT updated_at_ns FROM payroll_provider_id WHERE company_id = ?1 AND person_id = ?2",
                (h.company, person),
                |r| r.get(0),
            )
            .optional()?;
        let used: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM payroll_provider_id WHERE company_id = ?1)",
            [h.company],
            |r| r.get(0),
        )?;
        if let Some(at) = at {
            s.state = State::Done;
            s.at_ns = Some(at as u64);
        } else if !used {
            // A company that doesn't export to a payroll provider has no IDs.
            s.state = State::Skipped;
        }
    }
    steps.push(s);

    let starts = local_midnight_ns(&h.start, &tz)?;
    let redeemed = inv.as_ref().is_some_and(|i| i.8.is_some());
    let mut s = step(
        "access_starts",
        if cancelled {
            State::Skipped
        } else if now >= starts && redeemed {
            State::Done
        } else if now >= starts {
            State::Late
        } else {
            State::Scheduled
        },
        WaitsOn::App,
    );
    s.at_ns = Some(starts);
    steps.push(s);

    // The first clock-in ends onboarding.
    let mut s = step(
        "first_clock_in",
        if cancelled {
            State::Skipped
        } else if now >= starts {
            State::NotStarted
        } else {
            State::Scheduled
        },
        WaitsOn::Person,
    );
    s.who = Some(h.name.clone());
    let mut clocked: Option<u64> = None;
    if let Some(person) = h.person {
        clocked = conn
            .query_row(
                "SELECT MIN(started_at_ns) FROM time_entry WHERE person_id = ?1 AND started_at_ns >= ?2",
                rusqlite::params![person, starts.saturating_sub(DAY_NS) as i64],
                |r| r.get::<_, Option<i64>>(0),
            )?
            .map(|v| v as u64);
    }
    if let Some(at) = clocked {
        s.state = State::Done;
        s.at_ns = Some(at);
    } else if !cancelled
        && steps
            .iter()
            .all(|x| matches!(x.state, State::Done | State::Skipped))
    {
        // Someone who never clocks in (salaried) finishes with the rest.
        s.state = State::Skipped;
    }
    steps.push(s);

    let p = Pipeline {
        kind: Kind::Joining,
        hire_id: Some(h.id),
        person_id: h.person,
        name: h.name.clone(),
        place_id: place,
        place: place_name,
        job_title: title_name(conn, h.title)?,
        date: h.start.clone(),
        steps,
        status: if cancelled {
            Status::Cancelled
        } else {
            Status::Waiting
        },
        next: None,
        finished_at_ns: if cancelled { h.decided_at } else { None },
    };
    let mut p = finish(p, now);
    if let Some(at) = clocked {
        // The first clock-in marks onboarding done (board 90).
        p.status = Status::Done;
        p.next = None;
        p.finished_at_ns = Some(at);
    }
    Ok(p)
}

struct Leaver {
    person: i64,
    last_day: String,
    ends: u64,
    by: String,
    at: u64,
    leave_type: Option<String>,
    shifts_removed: u32,
}

fn leaving(conn: &Connection, l: &Leaver, now: u64) -> CoreResult<Option<Pipeline>> {
    // The job that ended on the last day (or the newest one) says where.
    let job: Option<(i64, i64, Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT id, company_id, location_id, job_title_id FROM job WHERE person_id = ?1
             ORDER BY (end_date = ?2) DESC, end_date DESC, id DESC LIMIT 1",
            (l.person, &l.last_day),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((job, company, location, title)) = job else {
        return Ok(None);
    };
    let place = location.unwrap_or(company);
    let (place_name, tz) = place_name(conn, place)?;
    let name: String = conn.query_row(
        "SELECT display_name FROM person WHERE id = ?1",
        [l.person],
        |r| r.get(0),
    )?;
    let recorder = name_of(conn, &l.by)?;
    let manager = manager_name(conn, Some(job))?.or(Some(recorder.clone()));
    let mut steps = Vec::new();

    let mut s = step("last_day", State::Done, WaitsOn::Manager);
    s.who = Some(recorder);
    s.at_ns = Some(l.at);
    steps.push(s);

    let mut s = step("invites_cancelled", State::Done, WaitsOn::App);
    s.at_ns = Some(l.at);
    steps.push(s);

    // Shifts after the last day came off the schedule; the manager covers them.
    let mut s = step("shifts_removed", State::Done, WaitsOn::App);
    s.at_ns = Some(l.at);
    s.count = l.shifts_removed;
    steps.push(s);

    let mut s = step(
        "access_ends",
        if now >= l.ends {
            State::Done
        } else {
            State::Scheduled
        },
        WaitsOn::App,
    );
    s.at_ns = Some(l.ends);
    steps.push(s);

    // Grants still running past the end: the recorder couldn't end them (#197).
    let mut left = 0u32;
    for p in access_principals(conn, l.person)? {
        left += conn.query_row(
            "SELECT COUNT(*) FROM access_grant WHERE principal = ?1 AND revoked_at_ns IS NULL
               AND (valid_to_ns IS NULL OR valid_to_ns > ?2)",
            rusqlite::params![p, l.ends as i64],
            |r| r.get::<_, u32>(0),
        )?;
    }
    let mut s = step(
        "roles_left",
        if left == 0 {
            State::Done
        } else if now >= l.ends {
            State::Late
        } else {
            State::NotStarted
        },
        if left == 0 {
            WaitsOn::App
        } else {
            WaitsOn::Owner
        },
    );
    s.count = left;
    if left == 0 {
        s.at_ns = Some(l.at);
    }
    steps.push(s);

    // Each item still held is its own hand-back row, due on the last day and
    // waiting on the manager (#586, board 93).
    for hb in crate::holdings::hand_back(conn, l.person, l.at)? {
        let mut s = step(
            "hand_back",
            if hb.status != "held" {
                State::Done
            } else if now >= l.ends {
                State::Late
            } else {
                State::NotStarted
            },
            WaitsOn::Manager,
        );
        s.who = manager.clone();
        s.item = Some(hb.label.clone());
        s.item_kind = Some(hb.kind.clone());
        s.holding_id = Some(hb.id);
        s.due_date = Some(l.last_day.clone());
        if hb.status != "held" {
            s.outcome = Some(hb.status.clone());
            s.at_ns = hb.closed_at_ns;
            s.skip_reason = hb.note.clone();
        }
        steps.push(s);
    }

    let at = Ctx2 {
        date: &l.last_day,
        place,
        tz: &tz,
        person: l.person,
        now,
    };
    let rule = crate::hr_checklist::final_pay_rule(
        crate::work_style::person_work_state(conn, l.person, company)?.as_deref(),
        l.leave_type.as_deref(),
    );
    let sheet = last_timesheet(conn, l, &tz, now, manager.clone())?;
    let mut sheet = Some(sheet);
    for t in tasks(conn, l.person, "offboarding")? {
        let mut c = checklist(conn, &t, WaitsOn::Manager, &manager, &at)?;
        if t.tag.as_deref() == Some("final_pay") {
            c.rule = Some(rule.into());
            // The last timesheet comes just before final pay (board 91).
            if let Some(s) = sheet.take() {
                steps.push(s);
            }
        }
        steps.push(c);
    }
    if let Some(s) = sheet {
        steps.push(s);
    }

    let p = Pipeline {
        kind: Kind::Leaving,
        hire_id: None,
        person_id: Some(l.person),
        name,
        place_id: place,
        place: place_name,
        job_title: title_name(conn, title)?,
        date: l.last_day.clone(),
        steps,
        status: Status::Waiting,
        next: None,
        finished_at_ns: None,
    };
    Ok(Some(finish(p, now)))
}

/// The last week the leaver worked: approved (done), submitted (waits on the
/// manager) or not yet sent (waits on them). Nobody worked: nothing to approve.
fn last_timesheet(
    conn: &Connection,
    l: &Leaver,
    tz: &str,
    now: u64,
    manager: Option<String>,
) -> CoreResult<Step> {
    let mut s = step("last_timesheet", State::NotStarted, WaitsOn::Person);
    let last: Option<i64> = conn.query_row(
        "SELECT MAX(started_at_ns) FROM time_entry WHERE person_id = ?1 AND started_at_ns < ?2",
        rusqlite::params![l.person, l.ends as i64],
        |r| r.get(0),
    )?;
    let Some(last) = last else {
        s.state = State::Skipped;
        s.waits_on = WaitsOn::App;
        return Ok(s);
    };
    let week = crate::localtime::week_start(last as u64, tz);
    s.item = Some(week.clone());
    let sheets: Vec<(String, Option<i64>)> = conn
        .prepare_cached(
            "SELECT status, decided_at_ns FROM timesheet WHERE person_id = ?1 AND week_start = ?2",
        )?
        .query_map((l.person, &week), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if !sheets.is_empty() && sheets.iter().all(|(st, _)| st == "approved") {
        s.state = State::Done;
        s.waits_on = WaitsOn::Manager;
        s.at_ns = sheets
            .iter()
            .filter_map(|(_, at)| *at)
            .max()
            .map(|v| v as u64);
        return Ok(s);
    }
    if sheets.iter().any(|(st, _)| st == "submitted") {
        s.waits_on = WaitsOn::Manager;
        s.who = manager;
    }
    // A week after access ends it is late.
    if now >= l.ends + 7 * DAY_NS {
        s.state = State::Late;
    }
    Ok(s)
}

fn readable(conn: &Connection, ctx: &Ctx, place: i64) -> bool {
    access::authorize(conn, ctx, cap::PEOPLE_READ, place).is_ok()
}

fn in_place(conn: &Connection, filter: Option<i64>, place: i64) -> CoreResult<bool> {
    Ok(match filter {
        None => true,
        Some(f) => f == place || access::ancestors(conn, place)?.contains(&f),
    })
}

/// Everyone joining or leaving whom the caller may see (people.read at the
/// place), at a place and its locations or everywhere: hires in progress,
/// leavers in progress, and both finished in the last 30 days. Soonest first.
pub fn progress(conn: &Connection, ctx: &Ctx, place: Option<i64>) -> CoreResult<Vec<Pipeline>> {
    if ctx.actor.is_empty()
        || ctx.actor == access::ANONYMOUS
        || ctx.actor == crate::audit::SYSTEM_ACTOR
    {
        return Err(CoreError::Denied("sign in first".into()));
    }
    let now = ctx.now_ns;
    let since = now.saturating_sub(FINISHED_DAYS * DAY_NS);
    let mut out = Vec::new();

    let mut stmt = conn.prepare(
        "SELECT id, company_id, location_id, person_id, display_name, email IS NOT NULL,
                job_title_id, needs_owner, start_date, status, requested_by, requested_at_ns,
                decided_by, decided_at_ns, invite_id, job_id
         FROM hire_request ORDER BY id DESC LIMIT ?1",
    )?;
    let hires = stmt
        .query_map([SCAN], |r| {
            Ok(Hire {
                id: r.get(0)?,
                company: r.get(1)?,
                location: r.get(2)?,
                person: r.get(3)?,
                name: r.get(4)?,
                email: r.get::<_, i64>(5)? != 0,
                title: r.get(6)?,
                needs_owner: r.get::<_, i64>(7)? != 0,
                start: r.get(8)?,
                status: r.get(9)?,
                requested_by: r.get(10)?,
                requested_at: r.get::<_, i64>(11)? as u64,
                decided_by: r.get(12)?,
                decided_at: r.get::<_, Option<i64>>(13)?.map(|v| v as u64),
                invite: r.get(14)?,
                job: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for h in &hires {
        let at = h.location.unwrap_or(h.company);
        if !readable(conn, ctx, at) || !in_place(conn, place, at)? {
            continue;
        }
        let p = joining(conn, h, now)?;
        if p.finished_at_ns.is_none_or(|f| f >= since) {
            out.push(p);
        }
    }

    // The newest last day per person.
    let mut stmt = conn.prepare(
        "SELECT o.person_id, o.last_day, o.access_ends_ns, o.recorded_by, o.recorded_at_ns,
                o.leave_type, o.shifts_removed
         FROM offboarding o
         WHERE o.id = (SELECT MAX(id) FROM offboarding WHERE person_id = o.person_id)
         ORDER BY o.id DESC LIMIT ?1",
    )?;
    let leavers = stmt
        .query_map([SCAN], |r| {
            Ok(Leaver {
                person: r.get(0)?,
                last_day: r.get(1)?,
                ends: r.get::<_, i64>(2)? as u64,
                by: r.get(3)?,
                at: r.get::<_, i64>(4)? as u64,
                leave_type: r.get(5)?,
                shifts_removed: r.get::<_, i64>(6)? as u32,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for l in &leavers {
        let Some(p) = leaving(conn, l, now)? else {
            continue;
        };
        if !readable(conn, ctx, p.place_id) || !in_place(conn, place, p.place_id)? {
            continue;
        }
        if p.finished_at_ns.is_none_or(|f| f >= since) {
            out.push(p);
        }
    }
    out.sort_by(|a, b| {
        let done = |p: &Pipeline| matches!(p.status, Status::Done | Status::Cancelled);
        (done(a), &a.date, a.kind == Kind::Leaving).cmp(&(
            done(b),
            &b.date,
            b.kind == Kind::Leaving,
        ))
    });
    Ok(out)
}

#[cfg(test)]
mod tests;
