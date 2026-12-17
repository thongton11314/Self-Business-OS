//! Training programs (#625, decision 0081, boards 107 to 109).
//!
//! A program is an ordered list of steps people do on their phone: Read (text
//! or a PDF in Files), Watch (a YouTube or Vimeo link, opened in a new tab),
//! Quiz (multiple choice with a pass mark and a try limit) and Show a manager.
//! The Sign step reuses onboarding document signing and comes with #588.
//!
//! Programs have versions. Saving edits the draft (the version after the live
//! one); publishing makes it live. A "small fix" keeps finished people finished
//! and moves people part-way to the new text; "everyone does it again" closes
//! every open copy and gives everyone a new one, with earlier completions kept.
//!
//! Who it is for uses the announcement audience (companies, places, job
//! titles) and the same publish rights ([`ann::may_reach`]): the owner and
//! Global Admin anywhere, HR within their companies, a location manager their
//! own place only. A program remembers the level of who made it, and only
//! someone at that level or above edits it, so a manager can't change the
//! owner's programs.
//!
//! People are assigned by one core function, [`assign_person`], used when a
//! program is published and whenever a job is saved (a hire, a move, a new
//! title), so new people get what matches without anyone assigning it. A person
//! with two jobs gets one copy. Due dates use the place's local date.

use crate::access::{self, cap};
use crate::announcements::{self as ann, Audience};
use crate::{audit, email, localtime, mail_text, push, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_TITLE: usize = 120;
pub const MAX_STEPS: usize = 30;
pub const MAX_STEP_TEXT: usize = 20_000;
pub const MAX_QUESTIONS: usize = 20;
pub const MAX_ANSWERS: usize = 6;
pub const MAX_ANSWER_TEXT: usize = 300;
pub const MAX_MINUTES: u32 = 240;
pub const MAX_DUE_DAYS: u32 = 365;
pub const MAX_REPEAT_MONTHS: u32 = 60;
pub const MAX_TRIES: u32 = 10;
/// Due this many days after the start date when the program doesn't say.
pub const DEFAULT_DUE_DAYS: u32 = 14;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Read,
    Watch,
    Quiz,
    Show,
    /// "I agree" and a typed name on an onboarding document (#645).
    Sign,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub prompt: String,
    pub answers: Vec<String>,
    /// Index of the right answer.
    pub right: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub title: String,
    /// Read: the text. Show a manager: what to show. Others: an optional note.
    #[serde(default)]
    pub body: String,
    /// Read: a PDF in Files instead of (or with) text.
    #[serde(default)]
    pub file_id: Option<i64>,
    /// Watch: the YouTube or Vimeo link.
    #[serde(default)]
    pub url: Option<String>,
    pub minutes: u32,
    /// Quiz: right answers needed to pass.
    #[serde(default)]
    pub pass_mark: u32,
    /// Quiz: tries before a manager resets it; 0 means no limit.
    #[serde(default)]
    pub max_tries: u32,
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Sign: the onboarding document to sign (#588).
    #[serde(default)]
    pub doc_id: Option<i64>,
}

/// Everything one version says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    pub title: String,
    pub audience: Audience,
    /// New people: due this many days after their start date.
    pub due_new_days: Option<u32>,
    /// People already here when it's published: due on this date
    /// (YYYY-MM-DD); without it, `due_new_days` from the publish day.
    pub due_fixed: Option<String>,
    /// Do it again every this many months.
    pub repeat_months: Option<u32>,
    pub steps: Vec<Step>,
}

/// A program as the builder shows it: the draft when there is one, else the
/// live version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub id: i64,
    pub status: String,
    pub live_version: u32,
    /// The version being edited, when there are unpublished changes.
    pub draft_version: Option<u32>,
    pub plan: Plan,
    pub audience_label: String,
    /// People the shown plan reaches today (current and upcoming jobs).
    pub reach: u32,
    pub can_edit: bool,
    pub created_by: String,
    pub updated_at_ns: u64,
}

/// A row of the Programs list (board 107).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub live_version: u32,
    pub has_draft: bool,
    pub audience_label: String,
    pub steps: u32,
    pub minutes: u32,
    pub due_new_days: Option<u32>,
    pub due_fixed: Option<String>,
    pub repeat_months: Option<u32>,
    /// People with a copy of the current round.
    pub assigned: u32,
    pub done: u32,
    /// Open copies past their due date.
    pub late: u32,
    /// A manager's own program: their name, shown as "by Tina Vo".
    pub made_by_manager: Option<String>,
    pub can_edit: bool,
}

/// What the publish dialog says (board 109).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishPreview {
    pub version: u32,
    /// Nothing published yet: no "what changed" choice.
    pub first: bool,
    pub reach: u32,
    /// Of those, people who finished the live version's round.
    pub finished: u32,
    /// People part-way.
    pub working: u32,
    /// Counts by place and by job title, for the chips.
    pub groups: Vec<(String, u32)>,
    /// Due date for people already here, as published now.
    pub due_now: String,
}

/// The starter templates (board 107), drafts to edit.
pub const TEMPLATES: &[(&str, &str)] = &[
    ("tools", "Tool cleaning and disinfection"),
    ("chemicals", "Chemical safety: labels and safety sheets"),
    ("clients", "How we treat clients"),
    ("rules", "Company rules (from your handbook)"),
];

// --- Who may do what -------------------------------------------------------

/// 2 owner or Global Admin, 1 HR (people.manage on a company), 0 otherwise.
fn caller_level(conn: &Connection, ctx: &Ctx) -> CoreResult<u8> {
    if ann::anywhere(conn, ctx)? {
        return Ok(2);
    }
    let hr = companies(conn)?
        .into_iter()
        .any(|c| access::allows(conn, ctx, cap::PEOPLE_MANAGE, c));
    Ok(if hr { 1 } else { 0 })
}

fn companies(conn: &Connection) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM node WHERE kind = 'legal_entity' AND status = 'active'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Places the caller runs or staffs, with their company.
pub(crate) fn caller_places(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<(i64, i64)>> {
    let all: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT id, legal_entity_id FROM node
             WHERE kind = 'location' AND status = 'active' AND legal_entity_id IS NOT NULL",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(all
        .into_iter()
        .filter(|(p, _)| {
            access::allows(conn, ctx, cap::PEOPLE_MANAGE, *p)
                || access::allows(conn, ctx, cap::PEOPLE_STAFFING, *p)
        })
        .collect())
}

/// May the caller see a program for this audience? Senders, plus managers of
/// a place it covers (read-only).
fn can_see(conn: &Connection, ctx: &Ctx, a: &Audience) -> CoreResult<bool> {
    if ann::may_reach(conn, ctx, a)? {
        return Ok(true);
    }
    Ok(caller_places(conn, ctx)?.iter().any(|(p, c)| {
        (a.places.is_empty() || a.places.contains(p))
            && (a.companies.is_empty() || a.companies.contains(c))
    }))
}

struct Row {
    status: String,
    level: u8,
    live_version: u32,
    created_by: String,
    updated_at_ns: u64,
}

fn row(conn: &Connection, id: i64) -> CoreResult<Row> {
    conn.query_row(
        "SELECT status, level, live_version, created_by, updated_at_ns
         FROM training_program WHERE id = ?1",
        [id],
        |r| {
            Ok(Row {
                status: r.get(0)?,
                level: r.get::<_, i64>(1)? as u8,
                live_version: r.get::<_, i64>(2)? as u32,
                created_by: r.get(3)?,
                updated_at_ns: r.get::<_, i64>(4)? as u64,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("program {id}")))
}

pub(crate) fn plan_of(conn: &Connection, id: i64, version: u32) -> CoreResult<Option<Plan>> {
    let text: Option<String> = conn
        .query_row(
            "SELECT plan FROM training_version WHERE program_id = ?1 AND version = ?2",
            params![id, version],
            |r| r.get(0),
        )
        .optional()?;
    text.map(|t| {
        serde_json::from_str(&t).map_err(|e| CoreError::Invalid(format!("stored plan: {e}")))
    })
    .transpose()
}

/// The draft version number, when there are unpublished changes.
fn draft_version(conn: &Connection, id: i64, live: u32) -> CoreResult<Option<u32>> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM training_version
         WHERE program_id = ?1 AND version = ?2 AND published_at_ns IS NULL",
        params![id, live + 1],
        |r| r.get(0),
    )?;
    Ok((n > 0).then_some(live + 1))
}

/// The plan the builder shows: the draft, else the live one.
fn shown_plan(conn: &Connection, id: i64, r: &Row) -> CoreResult<(Plan, Option<u32>)> {
    let draft = draft_version(conn, id, r.live_version)?;
    let v = draft.unwrap_or(r.live_version);
    let plan = plan_of(conn, id, v)?
        .ok_or_else(|| CoreError::NotFound(format!("program {id} version {v}")))?;
    Ok((plan, draft))
}

fn live_audience(conn: &Connection, id: i64) -> CoreResult<Audience> {
    let mut a = Audience::default();
    let rows: Vec<(String, i64)> = conn
        .prepare_cached(
            "SELECT kind, ref_id FROM training_target WHERE program_id = ?1 ORDER BY kind, ref_id",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (k, r) in rows {
        match k.as_str() {
            "company" => a.companies.push(r),
            "place" => a.places.push(r),
            _ => a.job_titles.push(r),
        }
    }
    Ok(a)
}

fn may_edit(conn: &Connection, ctx: &Ctx, id: i64, r: &Row) -> CoreResult<bool> {
    if caller_level(conn, ctx)? < r.level || r.status == "archived" {
        return Ok(false);
    }
    let (plan, _) = shown_plan(conn, id, r)?;
    if !ann::may_reach(conn, ctx, &plan.audience)? {
        return Ok(false);
    }
    if r.live_version > 0 && !ann::may_reach(conn, ctx, &live_audience(conn, id)?)? {
        return Ok(false);
    }
    Ok(true)
}

fn check_edit(conn: &Connection, ctx: &Ctx, id: i64, action: &str) -> CoreResult<Row> {
    ann::signed_in(ctx)?;
    let r = row(conn, id)?;
    if r.status == "archived" {
        return Err(CoreError::Invalid("the program is archived".into()));
    }
    if !may_edit(conn, ctx, id, &r)? {
        access::audit_denied(conn, ctx, action, None);
        return Err(CoreError::Denied("you can't change this program".into()));
    }
    Ok(r)
}

// --- Checking a plan -------------------------------------------------------

fn text(s: &str, max: usize, what: &str) -> CoreResult<String> {
    let t = s.trim();
    if t.chars().count() > max {
        return Err(CoreError::Invalid(format!(
            "the {what} is longer than {max} characters"
        )));
    }
    Ok(t.to_string())
}

/// Only YouTube and Vimeo links, over https.
pub fn video_link_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    matches!(
        host,
        "youtube.com" | "youtu.be" | "vimeo.com" | "player.vimeo.com"
    ) && url.len() <= 300
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c == '"' || c == '<')
}

fn clean_step(conn: &Connection, ctx: &Ctx, s: &Step, n: usize) -> CoreResult<Step> {
    let what = |w: &str| format!("step {n} {w}");
    let title = ann::clean_text(&s.title, MAX_TITLE, &what("title"))?;
    let body = text(&s.body, MAX_STEP_TEXT, &what("text"))?;
    if s.minutes > MAX_MINUTES {
        return Err(CoreError::Invalid(format!(
            "step {n} takes at most {MAX_MINUTES} minutes"
        )));
    }
    let mut out = Step {
        kind: s.kind,
        title,
        body,
        file_id: None,
        url: None,
        minutes: s.minutes,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: None,
    };
    match s.kind {
        StepKind::Sign => {
            let doc = s
                .doc_id
                .filter(|d| *d > 0)
                .ok_or_else(|| CoreError::Invalid(format!("step {n} needs a document to sign")))?;
            crate::hr_docs::check_step_doc(conn, ctx, doc).map_err(|e| match e {
                CoreError::Invalid(m) => CoreError::Invalid(format!("step {n}: {m}")),
                e => e,
            })?;
            out.doc_id = Some(doc);
        }
        StepKind::Read => {
            if out.body.is_empty() && s.file_id.is_none() {
                return Err(CoreError::Invalid(format!("step {n} needs text or a PDF")));
            }
            out.file_id = s.file_id;
        }
        StepKind::Watch => {
            let url = s.url.as_deref().unwrap_or_default().trim();
            if !video_link_ok(url) {
                return Err(CoreError::Invalid(format!(
                    "step {n} needs a YouTube or Vimeo link"
                )));
            }
            out.url = Some(url.to_string());
        }
        StepKind::Show => {
            if out.body.is_empty() {
                return Err(CoreError::Invalid(format!(
                    "step {n} needs to say what to show the manager"
                )));
            }
        }
        StepKind::Quiz => {
            if s.questions.is_empty() || s.questions.len() > MAX_QUESTIONS {
                return Err(CoreError::Invalid(format!(
                    "step {n} needs 1 to {MAX_QUESTIONS} questions"
                )));
            }
            for (i, q) in s.questions.iter().enumerate() {
                let prompt = ann::clean_text(&q.prompt, MAX_ANSWER_TEXT, &what("question"))?;
                if q.answers.len() < 2 || q.answers.len() > MAX_ANSWERS {
                    return Err(CoreError::Invalid(format!(
                        "step {n} question {} needs 2 to {MAX_ANSWERS} answers",
                        i + 1
                    )));
                }
                let answers = q
                    .answers
                    .iter()
                    .map(|a| ann::clean_text(a, MAX_ANSWER_TEXT, &what("answer")))
                    .collect::<CoreResult<Vec<_>>>()?;
                if q.right as usize >= answers.len() {
                    return Err(CoreError::Invalid(format!(
                        "step {n} question {} needs a right answer",
                        i + 1
                    )));
                }
                out.questions.push(Question {
                    prompt,
                    answers,
                    right: q.right,
                });
            }
            if s.pass_mark == 0 || s.pass_mark as usize > out.questions.len() {
                return Err(CoreError::Invalid(format!(
                    "step {n} pass mark must be 1 to {}",
                    out.questions.len()
                )));
            }
            if s.max_tries > MAX_TRIES {
                return Err(CoreError::Invalid(format!(
                    "step {n} allows at most {MAX_TRIES} tries"
                )));
            }
            out.pass_mark = s.pass_mark;
            out.max_tries = s.max_tries;
        }
    }
    Ok(out)
}

fn clean_plan(conn: &Connection, ctx: &Ctx, p: &Plan) -> CoreResult<Plan> {
    let title = ann::clean_text(&p.title, MAX_TITLE, "title")?;
    let audience = ann::clean_audience(conn, &p.audience)?;
    if p.due_new_days.is_some_and(|d| d > MAX_DUE_DAYS) {
        return Err(CoreError::Invalid(format!(
            "due at most {MAX_DUE_DAYS} days after the start date"
        )));
    }
    if p.repeat_months
        .is_some_and(|m| m == 0 || m > MAX_REPEAT_MONTHS)
    {
        return Err(CoreError::Invalid(format!(
            "repeat every 1 to {MAX_REPEAT_MONTHS} months"
        )));
    }
    let due_fixed = match p.due_fixed.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => {
            let day = localtime::day_number(d)
                .ok_or_else(|| CoreError::Invalid("the due date isn't a date".into()))?;
            let today = localtime::day_number(&ann::today(conn, ctx)?).unwrap_or(day);
            if day < today || day > today + MAX_DUE_DAYS as i64 {
                return Err(CoreError::Invalid(format!(
                    "the due date must be from today to {MAX_DUE_DAYS} days ahead"
                )));
            }
            Some(d.to_string())
        }
    };
    if p.steps.len() > MAX_STEPS {
        return Err(CoreError::Invalid(format!(
            "a program has at most {MAX_STEPS} steps"
        )));
    }
    let steps = p
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| clean_step(conn, ctx, s, i + 1))
        .collect::<CoreResult<Vec<_>>>()?;
    Ok(Plan {
        title,
        audience,
        due_new_days: p.due_new_days,
        due_fixed,
        repeat_months: p.repeat_months,
        steps,
    })
}

// --- Saving ----------------------------------------------------------------

fn event(conn: &Connection, ctx: &Ctx, action: &str, id: i64, after: String) -> CoreResult<()> {
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .record(&format!("training:{id}"))
            .after(after.as_bytes()),
    )?;
    Ok(())
}

/// Saves a new program or the draft of an existing one. Returns its id.
pub fn save(conn: &Connection, ctx: &Ctx, id: Option<i64>, plan: &Plan) -> CoreResult<i64> {
    ann::signed_in(ctx)?;
    let plan = clean_plan(conn, ctx, plan)?;
    if !ann::may_reach(conn, ctx, &plan.audience)? {
        access::audit_denied(conn, ctx, "training.save", None);
        return Err(CoreError::Denied(
            "you can't make training for those people".into(),
        ));
    }
    let json = serde_json::to_string(&plan).map_err(|e| CoreError::Invalid(e.to_string()))?;
    let now = ctx.now_ns as i64;
    let id = match id {
        None => {
            let level = caller_level(conn, ctx)?;
            conn.execute(
                "INSERT INTO training_program (title, status, level, live_version, created_by,
                     created_at_ns, updated_by, updated_at_ns)
                 VALUES (?1, 'draft', ?2, 0, ?3, ?4, ?3, ?4)",
                params![plan.title, level, ctx.actor, now],
            )?;
            let id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO training_version (program_id, version, plan, saved_by, saved_at_ns)
                 VALUES (?1, 1, ?2, ?3, ?4)",
                params![id, json, ctx.actor, now],
            )?;
            id
        }
        Some(id) => {
            let r = check_edit(conn, ctx, id, "training.save")?;
            let v = r.live_version + 1;
            conn.execute(
                "INSERT INTO training_version (program_id, version, plan, saved_by, saved_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (program_id, version) DO UPDATE
                     SET plan = excluded.plan, saved_by = excluded.saved_by,
                         saved_at_ns = excluded.saved_at_ns",
                params![id, v, json, ctx.actor, now],
            )?;
            // Never published: the list shows the draft's title.
            let title_sql = if r.live_version == 0 {
                "UPDATE training_program SET title = ?2, updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1"
            } else {
                "UPDATE training_program SET updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1"
            };
            conn.execute(title_sql, params![id, plan.title, ctx.actor, now])?;
            id
        }
    };
    event(conn, ctx, "training.save", id, json)?;
    Ok(id)
}

/// Starts a draft from a starter template, for the caller's own people.
pub fn from_template(conn: &Connection, ctx: &Ctx, key: &str) -> CoreResult<i64> {
    ann::signed_in(ctx)?;
    let mut plan = template(key)?;
    plan.audience = if ann::anywhere(conn, ctx)? {
        Audience::default()
    } else {
        let hr: Vec<i64> = companies(conn)?
            .into_iter()
            .filter(|c| access::allows(conn, ctx, cap::PEOPLE_MANAGE, *c))
            .collect();
        if hr.is_empty() {
            Audience {
                places: caller_places(conn, ctx)?.into_iter().map(|p| p.0).collect(),
                ..Default::default()
            }
        } else {
            Audience {
                companies: hr,
                ..Default::default()
            }
        }
    };
    let id = save(conn, ctx, None, &plan)?;
    conn.execute(
        "UPDATE training_program SET template = ?2 WHERE id = ?1",
        params![id, key],
    )?;
    Ok(id)
}

fn read(title: &str, body: &str, minutes: u32) -> Step {
    Step {
        kind: StepKind::Read,
        title: title.into(),
        body: body.into(),
        file_id: None,
        url: None,
        minutes,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: None,
    }
}

fn show(title: &str, body: &str, minutes: u32) -> Step {
    Step {
        kind: StepKind::Show,
        ..read(title, body, minutes)
    }
}

fn quiz(title: &str, questions: &[(&str, &[&str], u32)]) -> Step {
    Step {
        kind: StepKind::Quiz,
        pass_mark: questions.len() as u32,
        max_tries: 3,
        questions: questions
            .iter()
            .map(|(p, a, r)| Question {
                prompt: (*p).into(),
                answers: a.iter().map(|x| (*x).into()).collect(),
                right: *r,
            })
            .collect(),
        ..read(title, "", 3)
    }
}

/// A starter template's plan. Text is a starting point: the dialog asks the
/// owner to check their state's rules before publishing.
pub fn template(key: &str) -> CoreResult<Plan> {
    let title = TEMPLATES
        .iter()
        .find(|t| t.0 == key)
        .map(|t| t.1)
        .ok_or_else(|| CoreError::NotFound(format!("template {key}")))?;
    let steps = match key {
        "tools" => vec![
            read("Why we disinfect", "Clean tools protect clients and you from infections. Every reusable tool is cleaned and disinfected after each client; single-use items are thrown away or given to the client.", 2),
            read("Cleaning and disinfecting, step by step", "1. Remove debris with soap and water and a brush.\n2. Rinse and dry.\n3. Fully immerse in an EPA-registered disinfectant for the time on its label.\n4. Rinse, dry and store in a clean, closed container.\nCheck your state board's rules and add them here.", 5),
            quiz("Check what you learned", &[
                ("What do you do with a nail file after using it on a client?", &["Rinse it and put it back in the drawer", "Throw it away or give it to the client", "Spray it with disinfectant and reuse it"], 1),
                ("How long do tools stay in disinfectant?", &["A quick dip", "The full time on the label", "Overnight, always"], 1),
            ]),
            show("Disinfect a full set of tools while a manager watches", "Clean and disinfect a full set of implements and a pedicure basin while your manager watches.", 10),
        ],
        "chemicals" => vec![
            read("Reading a label", "Every product shows its hazards, how to use it safely and first aid on its label. Read it before using a product for the first time.", 3),
            read("Safety data sheets", "Safety data sheets (SDS) for every product are kept where everyone can find them. They say what to do if a product is spilled, splashed or breathed in.", 4),
            quiz("Check what you learned", &[
                ("Where do you find first aid for a product?", &["On its label and safety data sheet", "Ask a client", "There isn't any"], 0),
            ]),
        ],
        "clients" => vec![
            read("Welcome every client", "Greet clients when they arrive, tell them how long the wait is and offer them a seat.", 2),
            read("When something goes wrong", "Listen, apologize and fetch the manager. Never argue with a client.", 3),
            show("Check a client in and out", "Greet a client, check them in, and take payment while your manager watches.", 10),
        ],
        _ => vec![
            read("Company rules", "Paste or attach your handbook's rules here: hours and breaks, phones at work, dress code, tips policy.", 5),
            quiz("Check what you read", &[
                ("Who do you tell if you'll be late?", &["Nobody", "Your manager, before your shift", "A coworker"], 1),
            ]),
        ],
    };
    Ok(Plan {
        title: title.into(),
        audience: Audience::default(),
        due_new_days: Some(DEFAULT_DUE_DAYS),
        due_fixed: None,
        repeat_months: (key == "tools").then_some(12),
        steps,
    })
}

// --- Who it reaches and assignment ----------------------------------------

/// One job that hasn't ended: (person, company, place, title, start date).
type JobRow = (i64, i64, Option<i64>, Option<i64>, String);

fn job_matches(a: &Audience, j: &JobRow) -> bool {
    (a.companies.is_empty() || a.companies.contains(&j.1))
        && (a.places.is_empty() || j.2.is_some_and(|p| a.places.contains(&p)))
        && (a.job_titles.is_empty() || j.3.is_some_and(|t| a.job_titles.contains(&t)))
}

fn open_jobs(conn: &Connection, today: &str, person: Option<i64>) -> CoreResult<Vec<JobRow>> {
    Ok(conn
        .prepare_cached(
            "SELECT person_id, company_id, location_id, job_title_id, start_date FROM job
             WHERE (end_date IS NULL OR end_date >= ?1) AND (?2 IS NULL OR person_id = ?2)
             ORDER BY person_id, start_date, id",
        )?
        .query_map(params![today, person], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?)
}

/// Everyone a plan reaches: current and upcoming jobs, first matching job per
/// person (so two places means one copy).
fn matching(conn: &Connection, a: &Audience, today: &str) -> CoreResult<Vec<JobRow>> {
    let mut out: Vec<JobRow> = Vec::new();
    for j in open_jobs(conn, today, None)? {
        if job_matches(a, &j) && out.last().is_none_or(|o| o.0 != j.0) {
            out.push(j);
        }
    }
    Ok(out)
}

/// The local date at a place (the organization's when there is none).
pub(crate) fn local_today(conn: &Connection, ctx: &Ctx, place: Option<i64>) -> CoreResult<String> {
    let tz: Option<String> = match place {
        Some(p) => conn
            .query_row("SELECT time_zone FROM node WHERE id = ?1", [p], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    match tz {
        Some(tz) => Ok(localtime::local_date(ctx.now_ns, &tz)),
        None => ann::today(conn, ctx),
    }
}

pub(crate) fn plus_days(date: &str, n: u32) -> String {
    localtime::add_days(date, n as i64).unwrap_or_else(|| date.to_string())
}

/// When a person's copy is due. Someone starting later (or just started)
/// gets the days after their start; people already here when it's published
/// get the fixed date when there is one.
fn due_for(
    conn: &Connection,
    ctx: &Ctx,
    plan: &Plan,
    j: &JobRow,
    at_publish: bool,
) -> CoreResult<String> {
    let today = local_today(conn, ctx, j.2)?;
    let days = plan.due_new_days.unwrap_or(DEFAULT_DUE_DAYS);
    if j.4 > today {
        return Ok(plus_days(&j.4, days));
    }
    if at_publish {
        if let Some(d) = &plan.due_fixed {
            if *d >= today {
                return Ok(d.clone());
            }
        }
    }
    Ok(plus_days(&today, days))
}

/// The first version of the current round: the last "everyone does it again".
fn round_start(conn: &Connection, id: i64) -> CoreResult<u32> {
    Ok(conn
        .query_row(
            "SELECT max(version) FROM training_version
             WHERE program_id = ?1 AND mode = 'again' AND published_at_ns IS NOT NULL",
            [id],
            |r| r.get::<_, Option<i64>>(0),
        )?
        .unwrap_or(1) as u32)
}

/// Has the person a copy that counts for the current round (open, or finished
/// in this round)?
fn has_copy(conn: &Connection, id: i64, person: i64, round: u32) -> CoreResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM training_assignment
         WHERE program_id = ?1 AND person_id = ?2 AND closed_at_ns IS NULL
           AND (completed_at_ns IS NULL OR completed_version >= ?3)",
        params![id, person, round],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

pub(crate) fn notify(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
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
    let subject = mail_text::t(lang, "training.subject", &[("title", title)]);
    if let Some(p) = &principal {
        push::notify(
            conn,
            ctx.now_ns,
            p,
            &subject,
            &mail_text::t(lang, "training.push", &[]),
            "/today",
        )?;
    }
    if let Some(addr) = &mail {
        let body = mail_text::t(
            lang,
            "training.email",
            &[("title", title), ("due", &mail_text::date(lang, due))],
        );
        // A bad address never stops the others.
        email::enqueue(conn, ctx, "training", addr, &subject, &body, None).ok();
    }
    Ok(())
}

fn insert_copy(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    version: u32,
    j: &JobRow,
    due: &str,
    reason: &str,
) -> CoreResult<()> {
    conn.execute(
        "INSERT INTO training_assignment (program_id, person_id, version, reason, due_date, assigned_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, j.0, version, reason, due, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Gives a person every published program that matches one of their current
/// or upcoming jobs and that they don't already have for this round. Called
/// whenever a job is saved (a hire, a move, a new title). Each new copy sends
/// one email and one phone notification. Returns how many were added.
pub fn assign_person(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<u32> {
    let programs: Vec<(i64, u32)> = conn
        .prepare_cached(
            "SELECT id, live_version FROM training_program WHERE status = 'published' ORDER BY id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u32)))?
        .collect::<Result<_, _>>()?;
    if programs.is_empty() {
        return Ok(0);
    }
    let today = ann::today(conn, ctx)?;
    let jobs = open_jobs(conn, &today, Some(person))?;
    let mut added = 0;
    for (id, live) in programs {
        let a = live_audience(conn, id)?;
        let Some(j) = jobs.iter().find(|j| job_matches(&a, j)) else {
            continue;
        };
        if has_copy(conn, id, person, round_start(conn, id)?)? {
            continue;
        }
        let Some(plan) = plan_of(conn, id, live)? else {
            continue;
        };
        let due = due_for(conn, ctx, &plan, j, false)?;
        insert_copy(conn, ctx, id, live, j, &due, "job")?;
        notify(conn, ctx, person, &plan.title, &due)?;
        event(conn, ctx, "training.assign", id, format!("person:{person}"))?;
        added += 1;
    }
    Ok(added)
}

fn groups(conn: &Connection, people: &[JobRow]) -> CoreResult<Vec<(String, u32)>> {
    let mut places: BTreeMap<i64, u32> = BTreeMap::new();
    let mut titles: BTreeMap<i64, u32> = BTreeMap::new();
    for j in people {
        if let Some(p) = j.2 {
            *places.entry(p).or_default() += 1;
        }
        if let Some(t) = j.3 {
            *titles.entry(t).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for (p, n) in places {
        let name: String =
            conn.query_row("SELECT name FROM node WHERE id = ?1", [p], |r| r.get(0))?;
        out.push((name, n));
    }
    for (t, n) in titles {
        let name: String =
            conn.query_row("SELECT name FROM job_title WHERE id = ?1", [t], |r| {
                r.get(0)
            })?;
        out.push((name, n));
    }
    Ok(out)
}

fn draft_plan(conn: &Connection, id: i64, r: &Row) -> CoreResult<Plan> {
    let v = draft_version(conn, id, r.live_version)?
        .ok_or_else(|| CoreError::Invalid("there are no changes to publish".into()))?;
    plan_of(conn, id, v)?.ok_or_else(|| CoreError::NotFound(format!("program {id} version {v}")))
}

/// What publishing the draft now would do.
pub fn preview_publish(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<PublishPreview> {
    let r = check_edit(conn, ctx, id, "training.publish")?;
    let plan = draft_plan(conn, id, &r)?;
    let today = ann::today(conn, ctx)?;
    let people = matching(conn, &plan.audience, &today)?;
    let round = round_start(conn, id)?;
    let (mut finished, mut working) = (0, 0);
    for j in &people {
        let (open, done): (i64, i64) = conn.query_row(
            "SELECT
                 count(*) FILTER (WHERE completed_at_ns IS NULL),
                 count(*) FILTER (WHERE completed_at_ns IS NOT NULL AND completed_version >= ?3)
             FROM training_assignment
             WHERE program_id = ?1 AND person_id = ?2 AND closed_at_ns IS NULL",
            params![id, j.0, round],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if done > 0 {
            finished += 1;
        } else if open > 0 {
            working += 1;
        }
    }
    let due_now = match &plan.due_fixed {
        Some(d) if *d >= today => d.clone(),
        _ => plus_days(&today, plan.due_new_days.unwrap_or(DEFAULT_DUE_DAYS)),
    };
    Ok(PublishPreview {
        version: r.live_version + 1,
        first: r.live_version == 0,
        reach: people.len() as u32,
        finished,
        working,
        groups: groups(conn, &people)?,
        due_now,
    })
}

/// Publishes the draft. `again` (ignored the first time) closes every open
/// copy and gives everyone a new one; otherwise people who finished keep it
/// and people part-way move to the new version. Everyone newly given a copy
/// gets one email and one phone notification when `notify` is on. Returns
/// how many people now have a copy to do.
pub fn publish(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    again: bool,
    notify_people: bool,
) -> CoreResult<u32> {
    let r = check_edit(conn, ctx, id, "training.publish")?;
    let plan = draft_plan(conn, id, &r)?;
    if plan.steps.is_empty() {
        return Err(CoreError::Invalid("add at least one step first".into()));
    }
    let today = ann::today(conn, ctx)?;
    let people = matching(conn, &plan.audience, &today)?;
    if people.is_empty() {
        return Err(CoreError::Invalid("nobody matches who it's for".into()));
    }
    let v = r.live_version + 1;
    let first = r.live_version == 0;
    let again = again || first;
    let now = ctx.now_ns as i64;
    conn.execute(
        "UPDATE training_version SET published_by = ?3, published_at_ns = ?4, mode = ?5
         WHERE program_id = ?1 AND version = ?2",
        params![id, v, ctx.actor, now, if again { "again" } else { "fix" }],
    )?;
    conn.execute(
        "UPDATE training_program SET title = ?2, status = 'published', live_version = ?3,
             due_new_days = ?4, due_fixed = ?5, repeat_months = ?6, updated_by = ?7, updated_at_ns = ?8
         WHERE id = ?1",
        params![
            id,
            plan.title,
            v,
            plan.due_new_days,
            plan.due_fixed,
            plan.repeat_months,
            ctx.actor,
            now
        ],
    )?;
    conn.execute("DELETE FROM training_target WHERE program_id = ?1", [id])?;
    let mut ins = conn.prepare_cached(
        "INSERT INTO training_target (program_id, kind, ref_id) VALUES (?1, ?2, ?3)",
    )?;
    for (kind, ids) in [
        ("company", &plan.audience.companies),
        ("place", &plan.audience.places),
        ("title", &plan.audience.job_titles),
    ] {
        for x in ids {
            ins.execute(params![id, kind, x])?;
        }
    }
    if again {
        conn.execute(
            "UPDATE training_assignment SET closed_at_ns = ?2
             WHERE program_id = ?1 AND completed_at_ns IS NULL AND closed_at_ns IS NULL",
            params![id, now],
        )?;
    } else {
        conn.execute(
            "UPDATE training_assignment SET version = ?2
             WHERE program_id = ?1 AND completed_at_ns IS NULL AND closed_at_ns IS NULL",
            params![id, v],
        )?;
    }
    let round = if again { v } else { round_start(conn, id)? };
    let mut have = 0u32;
    for j in &people {
        if has_copy(conn, id, j.0, round)? {
            have += 1;
            continue;
        }
        let due = due_for(conn, ctx, &plan, j, true)?;
        insert_copy(
            conn,
            ctx,
            id,
            v,
            j,
            &due,
            if first || !again { "publish" } else { "again" },
        )?;
        if notify_people {
            notify(conn, ctx, j.0, &plan.title, &due)?;
        }
        have += 1;
    }
    event(
        conn,
        ctx,
        "training.publish",
        id,
        format!(
            "version {v}, {} people, {}",
            people.len(),
            if again { "again" } else { "fix" }
        ),
    )?;
    Ok(have)
}

/// Archives a program: no new copies; open ones close; records stay.
pub fn archive(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    check_edit(conn, ctx, id, "training.archive")?;
    let now = ctx.now_ns as i64;
    conn.execute(
        "UPDATE training_program SET status = 'archived', updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1",
        params![id, ctx.actor, now],
    )?;
    conn.execute(
        "UPDATE training_assignment SET closed_at_ns = ?2
         WHERE program_id = ?1 AND completed_at_ns IS NULL AND closed_at_ns IS NULL",
        params![id, now],
    )?;
    event(conn, ctx, "training.archive", id, String::new())
}

// --- Reading ---------------------------------------------------------------

/// One program for the builder.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Program> {
    ann::signed_in(ctx)?;
    let r = row(conn, id)?;
    let (plan, draft) = shown_plan(conn, id, &r)?;
    let seen = if r.live_version > 0 {
        live_audience(conn, id)?
    } else {
        plan.audience.clone()
    };
    if !can_see(conn, ctx, &seen)? && !can_see(conn, ctx, &plan.audience)? {
        access::audit_denied(conn, ctx, "training.get", None);
        return Err(CoreError::NotFound(format!("program {id}")));
    }
    let today = ann::today(conn, ctx)?;
    Ok(Program {
        id,
        status: r.status.clone(),
        live_version: r.live_version,
        draft_version: draft,
        audience_label: ann::label(conn, &plan.audience)?,
        reach: matching(conn, &plan.audience, &today)?.len() as u32,
        can_edit: may_edit(conn, ctx, id, &r)?,
        created_by: r.created_by.clone(),
        updated_at_ns: r.updated_at_ns,
        plan,
    })
}

/// How many people a plan would reach, for the builder's "21 people today".
pub fn reach(conn: &Connection, ctx: &Ctx, a: &Audience) -> CoreResult<u32> {
    ann::signed_in(ctx)?;
    let a = ann::clean_audience(conn, a)?;
    if !ann::may_reach(conn, ctx, &a)? {
        return Err(CoreError::Denied(
            "you can't make training for those people".into(),
        ));
    }
    Ok(matching(conn, &a, &ann::today(conn, ctx)?)?.len() as u32)
}

/// The Programs list: every program the caller may see, newest first.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Summary>> {
    ann::signed_in(ctx)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM training_program WHERE status <> 'archived' ORDER BY updated_at_ns DESC, id DESC",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let today = ann::today(conn, ctx)?;
    let mut out = Vec::new();
    for id in ids {
        let r = row(conn, id)?;
        let (plan, draft) = shown_plan(conn, id, &r)?;
        let audience = if r.live_version > 0 {
            live_audience(conn, id)?
        } else {
            plan.audience.clone()
        };
        if !can_see(conn, ctx, &audience)? {
            continue;
        }
        let live = if r.live_version > 0 {
            plan_of(conn, id, r.live_version)?.unwrap_or_else(|| plan.clone())
        } else {
            plan.clone()
        };
        let round = round_start(conn, id)?;
        let (assigned, done, late): (i64, i64, i64) = conn.query_row(
            "SELECT count(*),
                    count(*) FILTER (WHERE completed_at_ns IS NOT NULL),
                    count(*) FILTER (WHERE completed_at_ns IS NULL AND due_date < ?3)
             FROM training_assignment
             WHERE program_id = ?1 AND closed_at_ns IS NULL
               AND (completed_at_ns IS NULL OR completed_version >= ?2)",
            params![id, round, today],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let made_by_manager = if r.level == 0 {
            conn.query_row(
                "SELECT display_name FROM person WHERE principal = ?1",
                [&r.created_by],
                |r| r.get(0),
            )
            .optional()?
        } else {
            None
        };
        out.push(Summary {
            id,
            title: live.title.clone(),
            status: r.status.clone(),
            live_version: r.live_version,
            has_draft: draft.is_some() && r.live_version > 0,
            audience_label: ann::label(conn, &audience)?,
            steps: live.steps.len() as u32,
            minutes: live.steps.iter().map(|s| s.minutes).sum(),
            due_new_days: live.due_new_days,
            due_fixed: live.due_fixed.clone(),
            repeat_months: live.repeat_months,
            assigned: assigned as u32,
            done: done as u32,
            late: late as u32,
            made_by_manager,
            can_edit: may_edit(conn, ctx, id, &r)?,
        });
    }
    Ok(out)
}

pub mod doing;
pub mod progress;

#[cfg(test)]
mod tests;
