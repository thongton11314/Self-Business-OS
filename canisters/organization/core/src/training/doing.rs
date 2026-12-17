//! Doing training on the phone (#626, decision 0081, boards 110 and 111).
//!
//! A person sees their copies on Today and Me › Training and does the steps in
//! order: each opens once the one before is done. Read and Watch are done when
//! the person says so at the end; a Quiz is checked here (the right answers
//! never leave the canister) and locks after its last try until a manager lets
//! them try again; Show a manager waits for a manager's sign-off, and later
//! steps open meanwhile. When every step is done the copy is finished: a
//! repeating program gives a new copy due that many months later, and training
//! started off the clock goes to the manager as a time fix with its minutes.
//!
//! Only the person reads and writes their own copy here. Managers see progress
//! and sign off in #627.

use super::{plan_of, Plan, StepKind};
use crate::access::{self, cap};
use crate::announcements as ann;
use crate::{audit, hr_docs, localtime, people, tasks, time, time_fix, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

/// Where a step stands for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    /// The step to do now.
    Now,
    /// Show a manager: waiting for the sign-off.
    Waiting,
    /// A quiz out of tries, waiting for a manager to let them try again.
    Locked,
    /// Opens when the steps before it are done.
    Later,
}

/// One of the person's copies, for Today and the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyCopy {
    pub id: i64,
    pub program_id: i64,
    pub title: String,
    pub due_date: String,
    /// Days past the due date; 0 when not late.
    pub late_days: u32,
    pub steps: u32,
    pub steps_done: u32,
    pub minutes: u32,
    pub completed_at_ns: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffQuestion {
    pub prompt: String,
    pub answers: Vec<String>,
}

/// A step as the person sees it: no right answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffStep {
    pub kind: StepKind,
    pub title: String,
    pub body: String,
    pub file_id: Option<i64>,
    pub url: Option<String>,
    pub minutes: u32,
    pub pass_mark: u32,
    pub max_tries: u32,
    pub questions: Vec<StaffQuestion>,
    /// Sign: the document's latest text and their signature.
    pub doc: Option<hr_docs::StepDoc>,
    pub state: StepState,
    pub tries: u32,
    pub score: Option<u32>,
}

/// One copy opened on the phone (board 111).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub id: i64,
    pub title: String,
    pub version: u32,
    pub due_date: String,
    pub late_days: u32,
    pub steps: Vec<StaffStep>,
    /// Who can sign off Show a manager steps: managers of their place.
    pub sign_off_by: Vec<String>,
    /// Clocked in now, so time spent counts as work.
    pub on_clock: bool,
    pub completed_at_ns: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuizResult {
    pub score: u32,
    pub passed: bool,
    /// Tries left; `None` when there's no limit.
    pub tries_left: Option<u32>,
    pub locked: bool,
    pub copy: Copy,
}

pub(crate) struct CopyRow {
    pub(crate) id: i64,
    pub(crate) program_id: i64,
    pub(crate) person_id: i64,
    pub(crate) version: u32,
    pub(crate) due_date: String,
    pub(crate) completed_at_ns: Option<u64>,
    pub(crate) started_at_ns: Option<u64>,
}

fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    ann::signed_in(ctx)?;
    ann::my_person(conn, ctx)?
        .ok_or_else(|| CoreError::Denied("you are not on the team list yet".into()))
}

fn copy_row(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<CopyRow> {
    let person = me(conn, ctx)?;
    let r = conn
        .query_row(
            "SELECT id, program_id, person_id, version, due_date, completed_at_ns, started_at_ns
             FROM training_assignment WHERE id = ?1 AND closed_at_ns IS NULL",
            [id],
            |r| {
                Ok(CopyRow {
                    id: r.get(0)?,
                    program_id: r.get(1)?,
                    person_id: r.get(2)?,
                    version: r.get::<_, i64>(3)? as u32,
                    due_date: r.get(4)?,
                    completed_at_ns: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                    started_at_ns: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                })
            },
        )
        .optional()?;
    match r {
        Some(r) if r.person_id == person => Ok(r),
        // Someone else's copy looks the same as no copy.
        _ => Err(CoreError::NotFound(format!("training {id}"))),
    }
}

pub(crate) fn plan(conn: &Connection, c: &CopyRow) -> CoreResult<Plan> {
    plan_of(conn, c.program_id, c.version)?
        .ok_or_else(|| CoreError::NotFound(format!("training {}", c.id)))
}

/// (state, tries, score) by step.
/// Step number → (state, tries, best score).
pub(crate) type Progress = BTreeMap<u32, (String, u32, Option<u32>)>;

pub(crate) fn progress(conn: &Connection, id: i64) -> CoreResult<Progress> {
    let rows: Vec<(i64, String, i64, Option<i64>)> = conn
        .prepare_cached(
            "SELECT step, state, tries, score FROM training_progress WHERE assignment_id = ?1",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .map(|(s, st, t, sc)| (s as u32, (st, t as u32, sc.map(|v| v as u32))))
        .collect())
}

/// Each step's state: done, waiting and locked come from progress; the first
/// step not reached is Now when everything before it is done or waiting.
pub(crate) fn states(plan: &Plan, prog: &Progress) -> Vec<StepState> {
    let mut out = Vec::with_capacity(plan.steps.len());
    let mut open = true;
    for i in 0..plan.steps.len() as u32 {
        let s = match prog.get(&i).map(|p| p.0.as_str()) {
            Some("done") => StepState::Done,
            Some("waiting") => StepState::Waiting,
            Some("locked") => {
                open = false;
                StepState::Locked
            }
            _ if open => {
                open = false;
                StepState::Now
            }
            _ => StepState::Later,
        };
        out.push(s);
    }
    out
}

pub(crate) fn late_days(today: &str, due: &str) -> u32 {
    match (localtime::day_number(today), localtime::day_number(due)) {
        (Some(t), Some(d)) if t > d => (t - d) as u32,
        _ => 0,
    }
}

pub(crate) fn principal_of(conn: &Connection, person: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// A person's (job, place): their first current job's location.
pub(crate) fn place_of(
    conn: &Connection,
    person: i64,
    now_ns: u64,
) -> CoreResult<Option<(i64, i64)>> {
    let Some(p) = principal_of(conn, person)? else {
        return Ok(None);
    };
    Ok(people::current_jobs_of(conn, &p, now_ns)?
        .and_then(|(_, _, jobs)| jobs.first().map(|j| (j.id, j.place()))))
}

/// Managers who can sign off at a place: people.staffing there, not the caller.
pub(crate) fn managers_at(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
) -> CoreResult<Vec<(String, String)>> {
    let anc = access::ancestors(conn, place)?;
    let all: Vec<String> = conn
        .prepare_cached(
            "SELECT DISTINCT principal FROM access_grant
             WHERE revoked_at_ns IS NULL AND valid_from_ns <= ?1
               AND (valid_to_ns IS NULL OR valid_to_ns > ?1) AND principal != ?2
             ORDER BY principal",
        )?
        .query_map(params![ctx.now_ns as i64, &ctx.actor], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for p in all {
        let grants = access::active_grants(conn, &p, ctx.now_ns)?;
        // Location managers, not the owner or HR above them: they're on shift.
        if access::grants_allow(&grants, cap::PEOPLE_STAFFING, &anc)
            && !access::grants_allow(&grants, cap::ORG_MANAGE, &anc)
        {
            let name: Option<String> = conn
                .query_row(
                    "SELECT display_name FROM person WHERE principal = ?1",
                    [&p],
                    |r| r.get(0),
                )
                .optional()?;
            out.push((p.clone(), name.unwrap_or(p)));
        }
    }
    Ok(out)
}

fn build(conn: &Connection, ctx: &Ctx, c: &CopyRow) -> CoreResult<Copy> {
    let plan = plan(conn, c)?;
    let prog = progress(conn, c.id)?;
    let st = states(&plan, &prog);
    let today = ann::today(conn, ctx)?;
    let person = me(conn, ctx)?;
    let place = place_of(conn, person, ctx.now_ns)?;
    let sign_off_by = if plan.steps.iter().any(|s| s.kind == StepKind::Show) {
        match place {
            Some((_, p)) => managers_at(conn, ctx, p)?
                .into_iter()
                .map(|m| m.1)
                .collect(),
            None => vec![],
        }
    } else {
        vec![]
    };
    Ok(Copy {
        id: c.id,
        title: plan.title.clone(),
        version: c.version,
        due_date: c.due_date.clone(),
        late_days: if c.completed_at_ns.is_some() {
            0
        } else {
            late_days(&today, &c.due_date)
        },
        steps: plan
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let p = prog.get(&(i as u32));
                let doc = match (s.kind, s.doc_id) {
                    (StepKind::Sign, Some(d)) => hr_docs::step_doc(conn, d, person)?,
                    _ => None,
                };
                Ok(StaffStep {
                    kind: s.kind,
                    title: s.title.clone(),
                    body: s.body.clone(),
                    file_id: s.file_id,
                    url: s.url.clone(),
                    minutes: s.minutes,
                    pass_mark: s.pass_mark,
                    max_tries: s.max_tries,
                    questions: s
                        .questions
                        .iter()
                        .map(|q| StaffQuestion {
                            prompt: q.prompt.clone(),
                            answers: q.answers.clone(),
                        })
                        .collect(),
                    doc,
                    state: st[i],
                    tries: p.map(|x| x.1).unwrap_or(0),
                    score: p.and_then(|x| x.2),
                })
            })
            .collect::<CoreResult<_>>()?,
        sign_off_by,
        on_clock: time::open_of(conn, person, ctx.now_ns)?.is_some(),
        completed_at_ns: c.completed_at_ns,
    })
}

/// The person's copies: open ones by due date, then finished ones, newest first.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<MyCopy>> {
    let person = me(conn, ctx)?;
    let rows: Vec<(i64, i64, i64, String, Option<i64>)> = conn
        .prepare_cached(
            "SELECT id, program_id, version, due_date, completed_at_ns FROM training_assignment
             WHERE person_id = ?1 AND closed_at_ns IS NULL
             ORDER BY completed_at_ns IS NOT NULL, due_date, completed_at_ns DESC, id",
        )?
        .query_map([person], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let today = ann::today(conn, ctx)?;
    let mut out = Vec::new();
    for (id, program, version, due, done_at) in rows {
        let Some(plan) = plan_of(conn, program, version as u32)? else {
            continue;
        };
        let prog = progress(conn, id)?;
        out.push(MyCopy {
            id,
            program_id: program,
            title: plan.title.clone(),
            late_days: if done_at.is_some() {
                0
            } else {
                late_days(&today, &due)
            },
            due_date: due,
            steps: plan.steps.len() as u32,
            steps_done: prog.values().filter(|p| p.0 == "done").count() as u32,
            minutes: plan.steps.iter().map(|s| s.minutes).sum(),
            completed_at_ns: done_at.map(|v| v as u64),
        });
    }
    Ok(out)
}

/// One copy, step by step.
pub fn open(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Copy> {
    let c = copy_row(conn, ctx, id)?;
    build(conn, ctx, &c)
}

fn now_step(conn: &Connection, c: &CopyRow, plan: &Plan, step: u32) -> CoreResult<()> {
    if c.completed_at_ns.is_some() {
        return Err(CoreError::Invalid("this training is finished".into()));
    }
    let st = states(plan, &progress(conn, c.id)?);
    match st.get(step as usize) {
        Some(StepState::Now) => Ok(()),
        Some(StepState::Later) => Err(CoreError::Invalid(
            "finish the steps before it first".into(),
        )),
        Some(StepState::Locked) => Err(CoreError::Invalid(
            "your manager needs to let you try again".into(),
        )),
        Some(_) => Err(CoreError::Invalid("that step is already done".into())),
        None => Err(CoreError::NotFound(format!("step {}", step + 1))),
    }
}

/// The first action on a copy records when it started and whether on the clock.
fn mark_started(conn: &Connection, ctx: &Ctx, c: &CopyRow) -> CoreResult<()> {
    if c.started_at_ns.is_none() {
        let on = time::open_of(conn, c.person_id, ctx.now_ns)?.is_some();
        conn.execute(
            "UPDATE training_assignment SET started_at_ns = ?2, started_on_clock = ?3 WHERE id = ?1",
            params![c.id, ctx.now_ns as i64, on],
        )?;
    }
    Ok(())
}

pub(crate) fn set_state(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    step: u32,
    state: &str,
    tries: u32,
    score: Option<u32>,
) -> CoreResult<()> {
    conn.execute(
        "INSERT INTO training_progress (assignment_id, step, state, tries, score, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (assignment_id, step) DO UPDATE
             SET state = excluded.state, tries = excluded.tries, score = excluded.score,
                 updated_at_ns = excluded.updated_at_ns",
        params![id, step, state, tries, score, ctx.now_ns as i64],
    )?;
    Ok(())
}

pub(crate) fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    id: i64,
    after: String,
) -> CoreResult<()> {
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .record(&format!("training_copy:{id}"))
            .after(after.as_bytes()),
    )?;
    Ok(())
}

pub(crate) fn my_name(conn: &Connection, person: i64) -> CoreResult<String> {
    Ok(conn.query_row(
        "SELECT display_name FROM person WHERE id = ?1",
        [person],
        |r| r.get(0),
    )?)
}

/// Tells each manager of the person's place, as a Needs you item.
fn ask_managers(
    conn: &Connection,
    ctx: &Ctx,
    c: &CopyRow,
    title: &str,
    kind: &str,
) -> CoreResult<()> {
    let Some((_, place)) = place_of(conn, c.person_id, ctx.now_ns)? else {
        return Ok(());
    };
    for (m, _) in managers_at(conn, ctx, place)? {
        tasks::assign(
            conn,
            ctx,
            &m,
            title,
            &format!("{kind}:{}", c.id),
            Some(place),
            None,
        )?;
    }
    Ok(())
}

pub(crate) fn add_months(date: &str, n: u32) -> String {
    let Some(day) = localtime::day_number(date) else {
        return date.to_string();
    };
    let (y, m, d) = localtime::civil_from_days(day);
    let total = y * 12 + (m as i64 - 1) + n as i64;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    let nd = d.min(28);
    format!("{ny:04}-{nm:02}-{nd:02}")
}

/// Finishes the copy when every step is done. Returns whether it finished.
pub(crate) fn finish_if_done(
    conn: &Connection,
    ctx: &Ctx,
    c: &CopyRow,
    plan: &Plan,
) -> CoreResult<bool> {
    let prog = progress(conn, c.id)?;
    let done = (0..plan.steps.len() as u32).all(|i| prog.get(&i).is_some_and(|p| p.0 == "done"));
    if !done {
        return Ok(false);
    }
    conn.execute(
        "UPDATE training_assignment SET completed_at_ns = ?2, completed_version = version WHERE id = ?1",
        params![c.id, ctx.now_ns as i64],
    )?;
    let today = ann::today(conn, ctx)?;
    // A repeating program: the next copy, due that many months on.
    let live: Option<(u32, Option<i64>)> = conn
        .query_row(
            "SELECT live_version, repeat_months FROM training_program WHERE id = ?1 AND status = 'published'",
            [c.program_id],
            |r| Ok((r.get::<_, i64>(0)? as u32, r.get(1)?)),
        )
        .optional()?;
    if let Some((live, Some(months))) = live {
        if months > 0 {
            conn.execute(
                "INSERT INTO training_assignment (program_id, person_id, version, reason, due_date, assigned_at_ns)
                 VALUES (?1, ?2, ?3, 'repeat', ?4, ?5)",
                params![c.program_id, c.person_id, live, add_months(&today, months as u32), ctx.now_ns as i64],
            )?;
        }
    }
    // Started off the clock: the minutes go to the manager as a time fix.
    let on_clock: bool = conn.query_row(
        "SELECT coalesce(started_on_clock, 0) FROM training_assignment WHERE id = ?1",
        [c.id],
        |r| r.get(0),
    )?;
    let minutes: u32 = plan.steps.iter().map(|s| s.minutes).sum();
    if !on_clock && minutes > 0 && time::open_of(conn, c.person_id, ctx.now_ns)?.is_none() {
        // A manager's sign-off can finish it: the fix is still the person's own.
        let as_person = principal_of(conn, c.person_id)?.map(|actor| Ctx {
            actor,
            now_ns: ctx.now_ns,
        });
        if let (Some((job, _)), Some(pctx)) = (place_of(conn, c.person_id, ctx.now_ns)?, as_person)
        {
            let fix = time_fix::request(
                conn,
                &pctx,
                &time_fix::FixInput {
                    entry_id: None,
                    job_id: Some(job),
                    start_ns: Some(
                        ctx.now_ns
                            .saturating_sub(minutes as u64 * 60 * 1_000_000_000),
                    ),
                    end_ns: Some(ctx.now_ns),
                    reason: format!("Training: {} ({minutes} minutes)", plan.title),
                },
            );
            // Ten fixes already waiting, or another rule: the training still counts as done.
            if let Ok(id) = fix {
                conn.execute(
                    "UPDATE training_assignment SET time_fix_id = ?2 WHERE id = ?1",
                    params![c.id, id],
                )?;
            }
        }
    }
    event(
        conn,
        ctx,
        "training.complete",
        c.id,
        format!("version {}", c.version),
    )?;
    Ok(true)
}

/// Marks the step to do now as done (Read, Watch), or as waiting for a
/// manager (Show a manager, who gets a Needs you item).
pub fn step_done(conn: &Connection, ctx: &Ctx, id: i64, step: u32) -> CoreResult<Copy> {
    let c = copy_row(conn, ctx, id)?;
    let plan = plan(conn, &c)?;
    now_step(conn, &c, &plan, step)?;
    let s = &plan.steps[step as usize];
    mark_started(conn, ctx, &c)?;
    match s.kind {
        StepKind::Read | StepKind::Watch => set_state(conn, ctx, id, step, "done", 0, None)?,
        StepKind::Show => {
            set_state(conn, ctx, id, step, "waiting", 0, None)?;
            let name = my_name(conn, c.person_id)?;
            ask_managers(
                conn,
                ctx,
                &c,
                &format!("Sign off {name}: {}", s.title),
                "training_signoff",
            )?;
        }
        StepKind::Quiz => return Err(CoreError::Invalid("answer the questions first".into())),
        StepKind::Sign => return Err(CoreError::Invalid("sign the document first".into())),
    }
    event(
        conn,
        ctx,
        "training.step_done",
        id,
        format!("step {}", step + 1),
    )?;
    let c = copy_row(conn, ctx, id)?;
    finish_if_done(conn, ctx, &c, &plan)?;
    build(conn, ctx, &copy_row(conn, ctx, id)?)
}

/// Signs a Sign step's document: "I agree" and the typed name, through the
/// onboarding document signing (#588). The latest version is signed, so a
/// program done again after the text changed signs the new version; one
/// already signed (inside or outside training) isn't signed again.
pub fn sign_step(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    step: u32,
    typed_name: &str,
) -> CoreResult<Copy> {
    let c = copy_row(conn, ctx, id)?;
    let plan = plan(conn, &c)?;
    now_step(conn, &c, &plan, step)?;
    let s = &plan.steps[step as usize];
    let doc = match (s.kind, s.doc_id) {
        (StepKind::Sign, Some(d)) => d,
        _ => return Err(CoreError::Invalid("this step isn't signed".into())),
    };
    mark_started(conn, ctx, &c)?;
    let signature = hr_docs::sign_for_step(conn, ctx, doc, typed_name)?;
    set_state(conn, ctx, id, step, "done", 0, None)?;
    event(
        conn,
        ctx,
        "training.sign",
        id,
        format!("step {} hr_doc_signature:{signature}", step + 1),
    )?;
    let c = copy_row(conn, ctx, id)?;
    finish_if_done(conn, ctx, &c, &plan)?;
    build(conn, ctx, &copy_row(conn, ctx, id)?)
}

/// Checks a quiz try. Passing marks the step done; the last failed try locks
/// it and asks the person's managers to let them try again.
pub fn answer_quiz(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    step: u32,
    answers: &[u32],
) -> CoreResult<QuizResult> {
    let c = copy_row(conn, ctx, id)?;
    let plan = plan(conn, &c)?;
    now_step(conn, &c, &plan, step)?;
    let s = &plan.steps[step as usize];
    if s.kind != StepKind::Quiz {
        return Err(CoreError::Invalid("that step isn't a quiz".into()));
    }
    if answers.len() != s.questions.len() {
        return Err(CoreError::Invalid("answer every question".into()));
    }
    for (q, a) in s.questions.iter().zip(answers) {
        if *a as usize >= q.answers.len() {
            return Err(CoreError::Invalid("pick one of the answers".into()));
        }
    }
    mark_started(conn, ctx, &c)?;
    let score = s
        .questions
        .iter()
        .zip(answers)
        .filter(|(q, a)| q.right == **a)
        .count() as u32;
    let passed = score >= s.pass_mark;
    let tries = progress(conn, id)?.get(&step).map(|p| p.1).unwrap_or(0) + 1;
    conn.execute(
        "INSERT INTO training_attempt (assignment_id, step, answers, score, passed, at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            step,
            serde_json::to_string(answers).unwrap_or_default(),
            score,
            passed,
            ctx.now_ns as i64
        ],
    )?;
    let locked = !passed && s.max_tries > 0 && tries >= s.max_tries;
    if passed {
        set_state(conn, ctx, id, step, "done", tries, Some(score))?;
    } else if locked {
        set_state(conn, ctx, id, step, "locked", tries, Some(score))?;
        let name = my_name(conn, c.person_id)?;
        ask_managers(
            conn,
            ctx,
            &c,
            &format!("Let {name} try the quiz again: {}", plan.title),
            "training_reset",
        )?;
    } else {
        // Not passed yet: the tries are kept and the step stays open.
        set_state(conn, ctx, id, step, "tried", tries, Some(score))?;
    }
    event(
        conn,
        ctx,
        "training.quiz_attempt",
        id,
        format!(
            "step {}, try {tries}, {score} of {}",
            step + 1,
            s.questions.len()
        ),
    )?;
    let c = copy_row(conn, ctx, id)?;
    finish_if_done(conn, ctx, &c, &plan)?;
    Ok(QuizResult {
        score,
        passed,
        tries_left: (s.max_tries > 0).then(|| s.max_tries.saturating_sub(tries)),
        locked,
        copy: build(conn, ctx, &copy_row(conn, ctx, id)?)?,
    })
}

#[cfg(test)]
mod tests;
