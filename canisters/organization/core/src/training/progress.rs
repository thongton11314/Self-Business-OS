//! Training progress for managers (#627, decision 0081, boards 112 and 113).
//!
//! Who has done what at a place: one row per person working there (or starting
//! soon), one column per program anyone there has a copy of. Managers of the
//! place, HR for its company and the owner see it; staff see only their own
//! copies, on Me › Training. From here a manager signs off Show a manager
//! steps (never their own), lets someone try a locked quiz again, reminds
//! someone who is late, and exports the grid as CSV for an inspector.
//!
//! Refreshers: a repeating program's next copy is made when the last one is
//! finished, due that many months later. The hourly timer reminds the person
//! and their place managers 60, 30 and 7 days before it is due, and once on
//! the day it lapses, when the cell turns Expired.
//!
//! One core function for the page, the endpoint and Ask (0037): [`grid`].

use super::doing::{self, CopyRow, StepState};
use super::{caller_places, local_today, plan_of, StepKind};
use crate::access::{self, cap};
use crate::{audit, email, localtime, mail_text, push, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellStatus {
    Done,
    InProgress,
    /// A Show a manager step waits for a sign-off.
    SignOff,
    /// A quiz is out of tries until a manager lets them try again.
    Locked,
    Late,
    /// A refresher past its due date: the last completion lapsed.
    Expired,
    NotStarted,
    /// The program isn't for this person (or no longer is).
    NotNeeded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub program_id: i64,
    pub copy_id: Option<i64>,
    pub status: CellStatus,
    /// Done: the day finished. Late, Expired, Not started, In progress: the due date.
    pub date: Option<String>,
    pub steps: u32,
    pub steps_done: u32,
    pub late_days: u32,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub program_id: i64,
    pub title: String,
    pub repeat_months: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub person_id: i64,
    pub name: String,
    pub job_title: Option<String>,
    /// Set when their job there hasn't started yet.
    pub starts: Option<String>,
    pub cells: Vec<Cell>,
}

/// A Show a manager step waiting for the caller (board 112, right).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignOffItem {
    pub copy_id: i64,
    pub step: u32,
    pub person: String,
    pub program: String,
    pub step_title: String,
    pub steps_done: u32,
    pub steps: u32,
    /// Best quiz score and question count, when the program has a quiz.
    pub quiz: Option<(u32, u32)>,
    /// False when it's the caller's own copy: someone else signs it.
    pub can_sign: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedItem {
    pub copy_id: i64,
    pub step: u32,
    pub person: String,
    pub program: String,
    pub tries: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LateItem {
    pub copy_id: i64,
    pub person: String,
    pub program: String,
    pub due_date: String,
    pub expired: bool,
    pub late_days: u32,
    /// Reminded in the last day: Remind is off until tomorrow.
    pub reminded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub place_id: i64,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub sign_offs: Vec<SignOffItem>,
    pub locked: Vec<LockedItem>,
    pub late: Vec<LateItem>,
}

const DAY_NS: u64 = 86_400 * 1_000_000_000;

/// Places the caller can see progress for: managers their place, HR their
/// companies' places, the owner every place.
pub fn places(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<i64>> {
    Ok(caller_places(conn, ctx)?
        .into_iter()
        .map(|(p, _)| p)
        .collect())
}

fn check_place(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<()> {
    if access::allows(conn, ctx, cap::PEOPLE_STAFFING, place)
        || access::allows(conn, ctx, cap::PEOPLE_MANAGE, place)
    {
        Ok(())
    } else {
        access::audit_denied(conn, ctx, "training.progress", Some(place));
        Err(CoreError::Denied(
            "you can see training only for places you manage".into(),
        ))
    }
}

struct Person {
    id: i64,
    name: String,
    principal: Option<String>,
    title: Option<String>,
    starts: Option<String>,
}

fn people_at(conn: &Connection, place: i64, today: &str) -> CoreResult<Vec<Person>> {
    type PersonRow = (i64, String, Option<String>, Option<String>, String);
    let rows: Vec<PersonRow> = conn
        .prepare_cached(
            "SELECT p.id, p.display_name, p.principal, t.name, min(j.start_date)
             FROM job j JOIN person p ON p.id = j.person_id
             LEFT JOIN job_title t ON t.id = j.job_title_id
             WHERE j.location_id = ?1 AND (j.end_date IS NULL OR j.end_date >= ?2)
             GROUP BY p.id ORDER BY p.display_name",
        )?
        .query_map(params![place, today], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .map(|(id, name, principal, title, start)| Person {
            id,
            name,
            principal,
            title,
            starts: (start.as_str() > today).then_some(start),
        })
        .collect())
}

struct CopyInfo {
    row: CopyRow,
    reason: String,
    reminded_at_ns: Option<u64>,
}

fn copies_of(conn: &Connection, person: i64) -> CoreResult<Vec<CopyInfo>> {
    let rows = conn
        .prepare_cached(
            "SELECT id, program_id, person_id, version, due_date, completed_at_ns, started_at_ns,
                    reason, reminded_at_ns
             FROM training_assignment WHERE person_id = ?1 AND closed_at_ns IS NULL
             ORDER BY id",
        )?
        .query_map([person], |r| {
            Ok(CopyInfo {
                row: CopyRow {
                    id: r.get(0)?,
                    program_id: r.get(1)?,
                    person_id: r.get(2)?,
                    version: r.get::<_, i64>(3)? as u32,
                    due_date: r.get(4)?,
                    completed_at_ns: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                    started_at_ns: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                },
                reason: r.get(7)?,
                reminded_at_ns: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn status_of(
    c: &CopyInfo,
    st: &[StepState],
    today: &str,
    tz: &str,
) -> (CellStatus, Option<String>, u32) {
    if let Some(at) = c.row.completed_at_ns {
        return (CellStatus::Done, Some(localtime::local_date(at, tz)), 0);
    }
    let late = doing::late_days(today, &c.row.due_date);
    let done = st.iter().filter(|s| **s == StepState::Done).count();
    let due = Some(c.row.due_date.clone());
    if st.contains(&StepState::Waiting) {
        (CellStatus::SignOff, due, late)
    } else if st.contains(&StepState::Locked) {
        (CellStatus::Locked, due, late)
    } else if late > 0 && c.reason == "repeat" {
        (CellStatus::Expired, due, late)
    } else if late > 0 {
        (CellStatus::Late, due, late)
    } else if done > 0 {
        (CellStatus::InProgress, due, 0)
    } else {
        (CellStatus::NotStarted, due, 0)
    }
}

fn tz_of(conn: &Connection, place: i64) -> CoreResult<String> {
    Ok(
        conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [place], |r| {
            r.get(0)
        })?,
    )
}

/// Who has done what at a place.
pub fn grid(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<Grid> {
    check_place(conn, ctx, place)?;
    let today = local_today(conn, ctx, Some(place))?;
    let tz = tz_of(conn, place)?;
    let people = people_at(conn, place, &today)?;
    // Programs anyone here has a copy of, in the order they were made.
    let mut columns: Vec<Column> = Vec::new();
    let mut per_person: Vec<(Person, Vec<CopyInfo>)> = Vec::new();
    for p in people {
        let copies = copies_of(conn, p.id)?;
        for c in &copies {
            if !columns.iter().any(|x| x.program_id == c.row.program_id) {
                let (title, repeat): (String, Option<i64>) = conn.query_row(
                    "SELECT title, repeat_months FROM training_program WHERE id = ?1",
                    [c.row.program_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                columns.push(Column {
                    program_id: c.row.program_id,
                    title,
                    repeat_months: repeat.filter(|m| *m > 0).map(|m| m as u32),
                });
            }
        }
        per_person.push((p, copies));
    }
    columns.sort_by_key(|c| c.program_id);
    let mut rows = Vec::new();
    let (mut sign_offs, mut locked, mut late) = (Vec::new(), Vec::new(), Vec::new());
    for (p, copies) in per_person {
        let mut cells = Vec::new();
        for col in &columns {
            // The newest copy of this program says where they stand.
            let Some(c) = copies
                .iter()
                .rev()
                .find(|c| c.row.program_id == col.program_id)
            else {
                cells.push(Cell {
                    program_id: col.program_id,
                    copy_id: None,
                    status: CellStatus::NotNeeded,
                    date: None,
                    steps: 0,
                    steps_done: 0,
                    late_days: 0,
                    version: 0,
                });
                continue;
            };
            let plan = doing::plan(conn, &c.row)?;
            let prog = doing::progress(conn, c.row.id)?;
            let st = doing::states(&plan, &prog);
            let (status, date, late_days) = status_of(c, &st, &today, &tz);
            let steps_done = st.iter().filter(|s| **s == StepState::Done).count() as u32;
            let mine = p.principal.as_deref() == Some(ctx.actor.as_str());
            for (i, s) in st.iter().enumerate() {
                if *s == StepState::Waiting {
                    let quiz = plan
                        .steps
                        .iter()
                        .enumerate()
                        .find(|(_, x)| x.kind == StepKind::Quiz)
                        .and_then(|(qi, q)| {
                            prog.get(&(qi as u32))
                                .and_then(|x| x.2)
                                .map(|sc| (sc, q.questions.len() as u32))
                        });
                    sign_offs.push(SignOffItem {
                        copy_id: c.row.id,
                        step: i as u32,
                        person: p.name.clone(),
                        program: plan.title.clone(),
                        step_title: plan.steps[i].title.clone(),
                        steps_done,
                        steps: plan.steps.len() as u32,
                        quiz,
                        can_sign: !mine,
                    });
                }
                if *s == StepState::Locked {
                    locked.push(LockedItem {
                        copy_id: c.row.id,
                        step: i as u32,
                        person: p.name.clone(),
                        program: plan.title.clone(),
                        tries: prog.get(&(i as u32)).map(|x| x.1).unwrap_or(0),
                    });
                }
            }
            if c.row.completed_at_ns.is_none() && late_days > 0 {
                late.push(LateItem {
                    copy_id: c.row.id,
                    person: p.name.clone(),
                    program: plan.title.clone(),
                    due_date: c.row.due_date.clone(),
                    expired: c.reason == "repeat",
                    late_days,
                    reminded: c.reminded_at_ns.is_some_and(|t| t + DAY_NS > ctx.now_ns),
                });
            }
            cells.push(Cell {
                program_id: col.program_id,
                copy_id: Some(c.row.id),
                status,
                date,
                steps: plan.steps.len() as u32,
                steps_done,
                late_days,
                version: c.row.version,
            });
        }
        rows.push(Row {
            person_id: p.id,
            name: p.name,
            job_title: p.title,
            starts: p.starts,
            cells,
        });
    }
    late.sort_by_key(|l| std::cmp::Reverse(l.late_days));
    Ok(Grid {
        place_id: place,
        columns,
        rows,
        sign_offs,
        locked,
        late,
    })
}

/// People at a place whose training is late or expired today, for the
/// schedule's warning (board 113). The caller already passed the schedule's
/// own permission check; this only names programs, never scores.
pub fn overdue_at(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
) -> CoreResult<Vec<(i64, Vec<String>, bool)>> {
    let today = local_today(conn, ctx, Some(place))?;
    let mut out = Vec::new();
    for p in people_at(conn, place, &today)? {
        let mut titles = Vec::new();
        let mut expired = false;
        for c in copies_of(conn, p.id)? {
            if c.row.completed_at_ns.is_some() || doing::late_days(&today, &c.row.due_date) == 0 {
                continue;
            }
            // Only the newest copy of a program counts.
            let newer: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM training_assignment
                                WHERE person_id = ?1 AND program_id = ?2 AND id > ?3 AND closed_at_ns IS NULL)",
                params![p.id, c.row.program_id, c.row.id],
                |r| r.get(0),
            )?;
            if newer {
                continue;
            }
            let title: String = conn.query_row(
                "SELECT title FROM training_program WHERE id = ?1",
                [c.row.program_id],
                |r| r.get(0),
            )?;
            expired |= c.reason == "repeat";
            titles.push(title);
        }
        if !titles.is_empty() {
            out.push((p.id, titles, expired));
        }
    }
    Ok(out)
}

/// A copy a manager acts on: it must belong to someone at a place they manage.
fn managed_copy(conn: &Connection, ctx: &Ctx, id: i64, action: &str) -> CoreResult<CopyInfo> {
    let person: Option<i64> = conn
        .query_row(
            "SELECT person_id FROM training_assignment WHERE id = ?1 AND closed_at_ns IS NULL",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let person = person.ok_or_else(|| CoreError::NotFound(format!("training {id}")))?;
    let place = doing::place_of(conn, person, ctx.now_ns)?;
    let ok = place.is_some_and(|(_, p)| {
        access::allows(conn, ctx, cap::PEOPLE_STAFFING, p)
            || access::allows(conn, ctx, cap::PEOPLE_MANAGE, p)
    });
    if !ok {
        access::audit_denied(conn, ctx, action, place.map(|x| x.1));
        return Err(CoreError::Denied(
            "only a manager of their place, HR or the owner can do that".into(),
        ));
    }
    copies_of(conn, person)?
        .into_iter()
        .find(|c| c.row.id == id)
        .ok_or_else(|| CoreError::NotFound(format!("training {id}")))
}

fn clean_note(note: Option<&str>) -> CoreResult<Option<String>> {
    let n = note.map(str::trim).filter(|n| !n.is_empty());
    if n.is_some_and(|n| n.chars().count() > 500) {
        return Err(CoreError::Invalid(
            "keep the note under 500 characters".into(),
        ));
    }
    Ok(n.map(str::to_string))
}

fn step_state(conn: &Connection, id: i64, step: u32) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT state FROM training_progress WHERE assignment_id = ?1 AND step = ?2",
            params![id, step],
            |r| r.get(0),
        )
        .optional()?)
}

/// Closes the Needs you items for a copy once nothing of that kind waits.
fn close_tasks(conn: &Connection, ctx: &Ctx, id: i64, kind: &str, state: &str) -> CoreResult<()> {
    let left: i64 = conn.query_row(
        "SELECT count(*) FROM training_progress WHERE assignment_id = ?1 AND state = ?2",
        params![id, state],
        |r| r.get(0),
    )?;
    if left == 0 {
        tasks::finish_record(conn, ctx, &format!("{kind}:{id}"))?;
    }
    Ok(())
}

/// Signs off a Show a manager step, with an optional note. Nobody signs off
/// their own; HR or the owner does.
pub fn sign_off(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    step: u32,
    note: Option<&str>,
) -> CoreResult<()> {
    let c = managed_copy(conn, ctx, id, "training.sign_off")?;
    if doing::principal_of(conn, c.row.person_id)?.as_deref() == Some(ctx.actor.as_str()) {
        return Err(CoreError::Denied(
            "someone else signs off your own training: HR or the owner".into(),
        ));
    }
    if step_state(conn, id, step)?.as_deref() != Some("waiting") {
        return Err(CoreError::Invalid(
            "that step isn't waiting for a sign-off".into(),
        ));
    }
    let note = clean_note(note)?;
    conn.execute(
        "UPDATE training_progress SET state = 'done', signed_by = ?3, signed_at_ns = ?4, note = ?5,
                updated_at_ns = ?4
         WHERE assignment_id = ?1 AND step = ?2",
        params![id, step, &ctx.actor, ctx.now_ns as i64, note],
    )?;
    close_tasks(conn, ctx, id, "training_signoff", "waiting")?;
    doing::event(
        conn,
        ctx,
        "training.sign_off",
        id,
        format!("step {}", step + 1),
    )?;
    let plan = doing::plan(conn, &c.row)?;
    doing::finish_if_done(conn, ctx, &c.row, &plan)?;
    Ok(())
}

/// "Not yet": the step goes back to the person to show again.
pub fn not_yet(conn: &Connection, ctx: &Ctx, id: i64, step: u32) -> CoreResult<()> {
    managed_copy(conn, ctx, id, "training.not_yet")?;
    if step_state(conn, id, step)?.as_deref() != Some("waiting") {
        return Err(CoreError::Invalid(
            "that step isn't waiting for a sign-off".into(),
        ));
    }
    conn.execute(
        "DELETE FROM training_progress WHERE assignment_id = ?1 AND step = ?2",
        params![id, step],
    )?;
    close_tasks(conn, ctx, id, "training_signoff", "waiting")?;
    doing::event(
        conn,
        ctx,
        "training.not_yet",
        id,
        format!("step {}", step + 1),
    )
}

/// Lets the person try a locked quiz again, with all its tries.
pub fn reset_quiz(conn: &Connection, ctx: &Ctx, id: i64, step: u32) -> CoreResult<()> {
    managed_copy(conn, ctx, id, "training.reset_quiz")?;
    if step_state(conn, id, step)?.as_deref() != Some("locked") {
        return Err(CoreError::Invalid("that quiz isn't locked".into()));
    }
    conn.execute(
        "DELETE FROM training_progress WHERE assignment_id = ?1 AND step = ?2",
        params![id, step],
    )?;
    close_tasks(conn, ctx, id, "training_reset", "locked")?;
    doing::event(
        conn,
        ctx,
        "training.reset_quiz",
        id,
        format!("step {}", step + 1),
    )
}

/// Sends one push and email to the person (title only), at most once a day.
fn tell(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    subject_key: &str,
    title: &str,
    due: &str,
) -> CoreResult<()> {
    let (principal, mail): (Option<String>, Option<String>) = conn.query_row(
        "SELECT principal, work_email FROM person WHERE id = ?1",
        [person],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let lang = principal
        .as_deref()
        .map(|p| mail_text::lang_of(conn, p))
        .unwrap_or_default();
    let date = mail_text::date(lang, due);
    let subject = mail_text::t(lang, subject_key, &[("title", title), ("due", &date)]);
    if let Some(p) = &principal {
        push::notify(
            conn,
            ctx.now_ns,
            p,
            &subject,
            &mail_text::t(lang, "training.push", &[]),
            "/me/training",
        )?;
    }
    if let Some(addr) = &mail {
        let body = mail_text::t(
            lang,
            "training.reminder_email",
            &[("title", title), ("due", &date)],
        );
        email::enqueue(conn, ctx, "training", addr, &subject, &body, None).ok();
    }
    Ok(())
}

/// A manager reminds someone about a copy they haven't finished.
pub fn remind(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let c = managed_copy(conn, ctx, id, "training.remind")?;
    if c.row.completed_at_ns.is_some() {
        return Err(CoreError::Invalid("they've finished it".into()));
    }
    if c.reminded_at_ns.is_some_and(|t| t + DAY_NS > ctx.now_ns) {
        return Err(CoreError::Invalid(
            "they were reminded today; try again tomorrow".into(),
        ));
    }
    let plan = doing::plan(conn, &c.row)?;
    tell(
        conn,
        ctx,
        c.row.person_id,
        "training.reminder",
        &plan.title,
        &c.row.due_date,
    )?;
    conn.execute(
        "UPDATE training_assignment SET reminded_at_ns = ?2 WHERE id = ?1",
        params![id, ctx.now_ns as i64],
    )?;
    doing::event(conn, ctx, "training.remind", id, String::new())
}

fn csv_field(s: &str) -> String {
    // Spreadsheet formulas never run from an export.
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn status_word(s: CellStatus) -> &'static str {
    match s {
        CellStatus::Done => "Done",
        CellStatus::InProgress => "In progress",
        CellStatus::SignOff => "Waiting for sign-off",
        CellStatus::Locked => "Quiz locked",
        CellStatus::Late => "Late",
        CellStatus::Expired => "Expired",
        CellStatus::NotStarted => "Not started",
        CellStatus::NotNeeded => "Not needed",
    }
}

/// The grid as CSV for an inspector: one line per person and program, with
/// dates, versions, quiz scores and who signed off. The export is logged.
pub fn csv(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<String> {
    let g = grid(conn, ctx, place)?;
    let tz = tz_of(conn, place)?;
    let mut out = String::from(
        "Person,Job title,Program,Version,Status,Assigned,Due,Completed,Quiz scores,Signed off by\n",
    );
    for r in &g.rows {
        for (col, cell) in g.columns.iter().zip(&r.cells) {
            let Some(id) = cell.copy_id else {
                continue;
            };
            let (assigned, due, done): (i64, String, Option<i64>) = conn.query_row(
                "SELECT assigned_at_ns, due_date, completed_at_ns FROM training_assignment WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?;
            let scores: Vec<String> = conn
                .prepare_cached(
                    "SELECT score FROM training_progress WHERE assignment_id = ?1 AND score IS NOT NULL ORDER BY step",
                )?
                .query_map([id], |x| x.get::<_, i64>(0))?
                .map(|s| s.map(|v| v.to_string()))
                .collect::<Result<_, _>>()?;
            let signers: Vec<String> = conn
                .prepare_cached(
                    "SELECT coalesce(p.display_name, g.signed_by) FROM training_progress g
                     LEFT JOIN person p ON p.principal = g.signed_by
                     WHERE g.assignment_id = ?1 AND g.signed_by IS NOT NULL ORDER BY g.step",
                )?
                .query_map([id], |x| x.get(0))?
                .collect::<Result<_, _>>()?;
            let line = [
                r.name.clone(),
                r.job_title.clone().unwrap_or_default(),
                col.title.clone(),
                cell.version.to_string(),
                status_word(cell.status).to_string(),
                localtime::local_date(assigned as u64, &tz),
                due,
                done.map(|d| localtime::local_date(d as u64, &tz))
                    .unwrap_or_default(),
                scores.join(" "),
                signers.join(" "),
            ];
            out.push_str(
                &line
                    .iter()
                    .map(|f| csv_field(f))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            out.push('\n');
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("training.export").record(&format!("node:{place}")),
    )?;
    Ok(out)
}

/// Refresher reminders, run hourly: 60, 30 and 7 days before a repeating
/// program's copy is due, and once on the day it lapses. The person gets a
/// push and email; each manager of their place gets a Needs you item. A
/// threshold already passed when this first runs is never sent late in a
/// burst: only the nearest one goes. Returns how many copies were reminded.
pub fn remind_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let open: Vec<(i64, i64, i64, u32, String)> = conn
        .prepare_cached(
            "SELECT id, person_id, program_id, version, due_date FROM training_assignment
             WHERE reason = 'repeat' AND completed_at_ns IS NULL AND closed_at_ns IS NULL",
        )?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, i64>(3)? as u32,
                r.get(4)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for (id, person, program, version, due) in open {
        let place = doing::place_of(conn, person, now_ns)?;
        let today = local_today(conn, &ctx, place.map(|p| p.1))?;
        let (Some(t), Some(d)) = (localtime::day_number(&today), localtime::day_number(&due))
        else {
            continue;
        };
        let left = d - t;
        let Some(mark) = [0i64, 7, 30, 60].into_iter().find(|m| left <= *m) else {
            continue;
        };
        let sent: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM training_refresher_sent
                            WHERE assignment_id = ?1 AND days_before <= ?2)",
            params![id, mark],
            |r| r.get(0),
        )?;
        if sent {
            continue;
        }
        for m in [0i64, 7, 30, 60].into_iter().filter(|m| *m >= mark) {
            conn.execute(
                "INSERT OR IGNORE INTO training_refresher_sent (assignment_id, days_before, sent_at_ns)
                 VALUES (?1, ?2, ?3)",
                params![id, m, now_ns as i64],
            )?;
        }
        let Some(plan) = plan_of(conn, program, version)? else {
            continue;
        };
        let key = if mark == 0 {
            "training.expired"
        } else {
            "training.refresher"
        };
        tell(conn, &ctx, person, key, &plan.title, &due)?;
        if let Some((_, p)) = place {
            let name = doing::my_name(conn, person)?;
            let title = if mark == 0 {
                format!("{name}'s {} has expired", plan.title)
            } else {
                format!("{name}'s {} is due again {due}", plan.title)
            };
            for (m, _) in doing::managers_at(conn, &ctx, p)? {
                tasks::assign(
                    conn,
                    &ctx,
                    &m,
                    &title,
                    &format!("training_late:{id}"),
                    Some(p),
                    Some(&due),
                )?;
            }
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests;
