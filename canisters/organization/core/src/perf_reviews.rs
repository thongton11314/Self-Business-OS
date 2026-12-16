//! Performance reviews (#536; decision 0069; mockup board 62).
//!
//! - **Cycle:** someone with `people.manage` (HR, the owner) starts a cycle for
//!   a period, yearly by default, for one company (#618, decision 0080; an
//!   older client's input without one covers every company the starter
//!   manages). Everyone with a job at that company during the period gets one
//!   review, with a reviewer: their job's
//!   manager, else a location manager at their place, else an owner. Nobody
//!   reviews themselves. Each person gets a self-review task and each reviewer a
//!   review task.
//! - **Steps:** the person sends a self review; the reviewer rates each active
//!   area 1 to 5, writes what went well and goals, and signs off, which locks
//!   it; the person then reads it, may reply and acknowledges. A change after
//!   sign-off needs a reason and is audited.
//! - **Privacy:** written text is sealed in the browser with vetKeys to three
//!   identities: the company's HR key (`hr:<company>:v<n>`, HR and the owner),
//!   the person (`person:<id>`) and the reviewer (`person:<reviewer>`). The
//!   canister stores only ciphertext and hands each caller only the copy their
//!   key opens. The person sees the reviewer's text and ratings only after
//!   sign-off. Ratings are plain numbers, so place and team averages work.
//! - **Who sees the team view:** the reviewer sees the people they review;
//!   `people.read` at the person's place (managers, HR, the owner) sees the row
//!   and its ratings, never the text unless they also hold the HR key.

use crate::access::{self, cap};
use crate::{audit, localtime, sensitive, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// One sealed copy's size limit: a few paragraphs.
pub const MAX_CIPHERTEXT: usize = 16 * 1024;
/// Areas a business can rate.
pub const MAX_AREAS: usize = 6;
const MAX_NAME: usize = 80;
const MAX_REASON: usize = 300;
/// People one cycle can hold, as a guard on one call's work.
const MAX_PEOPLE: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Open,
    Signed,
    Acknowledged,
}

impl Step {
    fn from_key(s: &str) -> Step {
        match s {
            "signed" => Step::Signed,
            "acknowledged" => Step::Acknowledged,
            _ => Step::Open,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Step::Open => "open",
            Step::Signed => "signed",
            Step::Acknowledged => "acknowledged",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CycleInput {
    pub name: String,
    pub first_day: String,
    pub last_day: String,
    pub self_due: String,
    pub manager_due: String,
    /// Only this company (#618); none covers every company the starter
    /// manages people at.
    pub company_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub id: i64,
    pub name: String,
    pub first_day: String,
    pub last_day: String,
    pub self_due: String,
    pub manager_due: String,
}

/// One sealed text, as three copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sealed3 {
    pub hr: Vec<u8>,
    pub person: Vec<u8>,
    pub reviewer: Vec<u8>,
}

/// A row in the team view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: i64,
    pub cycle_id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub company_id: i64,
    pub place_id: Option<i64>,
    pub reviewer_id: Option<i64>,
    pub reviewer_name: Option<String>,
    pub step: Step,
    pub self_sent: bool,
    pub manager_drafted: bool,
    /// Average of the ratings, times 10 (42 is 4.2); once signed.
    pub rating_x10: Option<u32>,
    /// The caller is this review's reviewer.
    pub mine_to_write: bool,
}

/// One review as the caller may see it. Copies are the ones the caller's key
/// opens: `Hr` for HR and the owner, `Person` for the person, `Reviewer` for
/// the reviewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub summary: Summary,
    pub cycle: Cycle,
    pub areas: Vec<Area>,
    /// (area id, rating); empty for the person until signed.
    pub ratings: Vec<(i64, u8)>,
    pub opens_with: Opener,
    /// The company's current HR key version, to seal new text with.
    pub hr_version: u32,
    /// The version the stored HR copies are sealed to.
    pub sealed_hr_version: u32,
    pub self_text: Option<Vec<u8>>,
    pub manager_text: Option<Vec<u8>>,
    pub reply_text: Option<Vec<u8>>,
    pub signed_at_ns: Option<u64>,
    pub acknowledged_at_ns: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opener {
    Hr,
    Person,
    Reviewer,
    /// Sees the row and ratings, no text.
    Nothing,
}

fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

fn root(conn: &Connection) -> CoreResult<i64> {
    crate::org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))
}

fn check_day(d: &str) -> CoreResult<String> {
    let d = d.trim();
    if localtime::add_days(d, 0).as_deref() != Some(d) {
        return Err(CoreError::Invalid("a date is YYYY-MM-DD".into()));
    }
    Ok(d.to_string())
}

fn check_ct(ct: &[u8]) -> CoreResult<()> {
    if ct.is_empty() || ct.len() > MAX_CIPHERTEXT {
        return Err(CoreError::Invalid(
            "the sealed text is the wrong size".into(),
        ));
    }
    Ok(())
}

fn check_sealed(s: &Sealed3) -> CoreResult<()> {
    check_ct(&s.hr)?;
    check_ct(&s.person)?;
    check_ct(&s.reviewer)
}

/// The active areas, in order. Anyone with a role.
pub fn areas(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Area>> {
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied("needs a role in this business".into()));
    }
    active_areas(conn)
}

fn active_areas(conn: &Connection) -> CoreResult<Vec<Area>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name FROM review_area WHERE active = 1 ORDER BY position, id",
    )?;
    let out = stmt
        .query_map([], |r| {
            Ok(Area {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Companies where the caller has `cap`.
fn companies_with(conn: &Connection, ctx: &Ctx, c: access::Cap) -> CoreResult<Vec<i64>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut stmt =
        conn.prepare_cached("SELECT id FROM node WHERE kind = 'legal_entity' ORDER BY id")?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        if access::grants_allow(&grants, c, &access::ancestors(conn, id)?) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Renames, reorders, adds or retires areas (the owner or HR, `people.manage`
/// at the organization or a company). `names` is the new active list, 1 to 6;
/// an area with a known id keeps its ratings. Audited.
pub fn set_areas(conn: &Connection, ctx: &Ctx, list: &[(Option<i64>, String)]) -> CoreResult<()> {
    let root = root(conn)?;
    if !access::allows(conn, ctx, cap::PEOPLE_MANAGE, root)
        && companies_with(conn, ctx, cap::PEOPLE_MANAGE)?.is_empty()
    {
        access::authorize(conn, ctx, cap::PEOPLE_MANAGE, root)?;
    }
    if list.is_empty() || list.len() > MAX_AREAS {
        return Err(CoreError::Invalid(format!("rate 1 to {MAX_AREAS} areas")));
    }
    conn.execute("UPDATE review_area SET active = 0", [])?;
    for (i, (id, name)) in list.iter().enumerate() {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(CoreError::Invalid(format!(
                "an area name is 1 to {MAX_NAME} characters"
            )));
        }
        let n = match id {
            Some(id) => conn.execute(
                "UPDATE review_area SET name = ?2, position = ?3, active = 1 WHERE id = ?1",
                rusqlite::params![id, name, i as i64 + 1],
            )?,
            None => 0,
        };
        if n == 0 {
            conn.execute(
                "INSERT INTO review_area (name, position) VALUES (?1, ?2)",
                rusqlite::params![name, i as i64 + 1],
            )?;
        }
    }
    let names: Vec<&str> = list.iter().map(|(_, n)| n.trim()).collect();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.review_areas")
            .node(root)
            .record("review_areas")
            .after(names.join("|").as_bytes()),
    )?;
    Ok(())
}

/// The reviewer for a person's job: the job's manager, else a location manager
/// at the place, else an owner; never the person.
fn pick_reviewer(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    manager: Option<i64>,
    place: Option<i64>,
    root: i64,
) -> CoreResult<Option<i64>> {
    if let Some(m) = manager.filter(|m| *m != person) {
        return Ok(Some(m));
    }
    let by_role = |role: &str, node: i64| -> CoreResult<Option<i64>> {
        Ok(conn
            .query_row(
                "SELECT p.id FROM access_grant g JOIN person p ON p.principal = g.principal
                 WHERE g.role = ?1 AND g.node_id = ?2 AND g.revoked_at_ns IS NULL
                   AND g.valid_from_ns <= ?3 AND (g.valid_to_ns IS NULL OR g.valid_to_ns > ?3)
                   AND p.id != ?4
                 ORDER BY g.id LIMIT 1",
                rusqlite::params![role, node, ctx.now_ns as i64, person],
                |r| r.get(0),
            )
            .optional()?)
    };
    if let Some(place) = place {
        if let Some(m) = by_role("location_manager", place)? {
            return Ok(Some(m));
        }
    }
    by_role("owner", root)
}

/// Starts a cycle for the companies the caller manages people at, or for one
/// of them (#618). Returns the cycle id and how many reviews it opened. Audited.
pub fn start_cycle(conn: &Connection, ctx: &Ctx, input: &CycleInput) -> CoreResult<(i64, u32)> {
    let mut companies = companies_with(conn, ctx, cap::PEOPLE_MANAGE)?;
    if let Some(c) = input.company_id {
        let kind: Option<String> = conn
            .query_row("SELECT kind FROM node WHERE id = ?1", [c], |r| r.get(0))
            .optional()?;
        if kind.as_deref() != Some("legal_entity") {
            return Err(CoreError::Invalid(format!("{c} is not a company")));
        }
        access::authorize(conn, ctx, cap::PEOPLE_MANAGE, c)?;
        companies.retain(|&x| x == c);
    }
    if companies.is_empty() {
        access::authorize(conn, ctx, cap::PEOPLE_MANAGE, root(conn)?)?;
    }
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(CoreError::Invalid(format!(
            "a cycle name is 1 to {MAX_NAME} characters"
        )));
    }
    let first = check_day(&input.first_day)?;
    let last = check_day(&input.last_day)?;
    let self_due = check_day(&input.self_due)?;
    let manager_due = check_day(&input.manager_due)?;
    if last < first {
        return Err(CoreError::Invalid(
            "the period ends before it starts".into(),
        ));
    }
    let (Some(a), Some(b)) = (localtime::day_number(&first), localtime::day_number(&last)) else {
        return Err(CoreError::Invalid("a date is YYYY-MM-DD".into()));
    };
    if b - a > 366 {
        return Err(CoreError::Invalid("a cycle covers up to a year".into()));
    }
    if manager_due < self_due {
        return Err(CoreError::Invalid(
            "reviews are due after self reviews".into(),
        ));
    }
    conn.execute(
        "INSERT INTO review_cycle (name, first_day, last_day, self_due, manager_due, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![name, &first, &last, &self_due, &manager_due, &ctx.actor, ctx.now_ns as i64],
    )?;
    let cycle = conn.last_insert_rowid();
    let root = root(conn)?;
    // One job per person: the earliest that overlaps the period.
    let mut stmt = conn.prepare_cached(
        "SELECT j.person_id, p.display_name, p.principal, j.company_id, j.location_id, j.manager_id
         FROM job j JOIN person p ON p.id = j.person_id
         WHERE j.start_date <= ?2 AND (j.end_date IS NULL OR j.end_date >= ?1)
         ORDER BY j.person_id, j.start_date, j.id",
    )?;
    let jobs = stmt
        .query_map([&first, &last], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut opened = 0u32;
    let mut last_person = None;
    for (person, name, principal, company, place, manager) in jobs {
        if last_person == Some(person) || !companies.contains(&company) {
            continue;
        }
        last_person = Some(person);
        if opened as usize >= MAX_PEOPLE {
            return Err(CoreError::Invalid(format!(
                "a cycle holds up to {MAX_PEOPLE} people"
            )));
        }
        let reviewer = pick_reviewer(conn, ctx, person, manager, place, root)?;
        conn.execute(
            "INSERT INTO perf_review (cycle_id, person_id, company_id, place_id, reviewer_id, hr_version,
                 updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                cycle,
                person,
                company,
                place,
                reviewer,
                sensitive::version(conn, company)? as i64,
                &ctx.actor,
                ctx.now_ns as i64
            ],
        )?;
        let id = conn.last_insert_rowid();
        opened += 1;
        if let Some(p) = &principal {
            tasks::assign(
                conn,
                ctx,
                p,
                "Write your self review",
                &format!("perf_self:{id}"),
                place.or(Some(company)),
                Some(&self_due),
            )?;
        }
        if let Some(r) = reviewer {
            let rp: Option<String> = conn
                .query_row("SELECT principal FROM person WHERE id = ?1", [r], |x| {
                    x.get(0)
                })
                .optional()?
                .flatten();
            if let Some(rp) = rp {
                tasks::assign(
                    conn,
                    ctx,
                    &rp,
                    &format!("Review {name}"),
                    &format!("perf_review:{id}"),
                    place.or(Some(company)),
                    Some(&manager_due),
                )?;
            }
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.review_cycle")
            .node(root)
            .record(&format!("review_cycle:{cycle}"))
            .after(
                format!(
                    "{name}|{first}|{last}|{opened}|{}",
                    input
                        .company_id
                        .map_or_else(|| "all".to_string(), |c| c.to_string())
                )
                .as_bytes(),
            ),
    )?;
    Ok((cycle, opened))
}

/// The cycles for companies where the caller holds a role (#618, 0080), newest
/// first: a cycle shows when one of its reviews is at such a company, or the
/// caller started it. Other companies' cycles stay out of sight.
pub fn cycles(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Cycle>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied("needs a role in this business".into()));
    }
    // Companies a grant sits at, above or below.
    let mut reach = std::collections::HashSet::new();
    let all: Vec<i64> = conn
        .prepare_cached("SELECT id FROM node WHERE kind = 'legal_entity'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut below = std::collections::HashSet::new();
    for g in &grants {
        below.extend(access::ancestors(conn, g.node_id)?);
    }
    for c in all {
        if below.contains(&c)
            || access::ancestors(conn, c)?
                .iter()
                .any(|a| grants.iter().any(|g| g.node_id == *a))
        {
            reach.insert(c);
        }
    }
    let mut at: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
    let mut stmt = conn.prepare_cached("SELECT DISTINCT cycle_id, company_id FROM perf_review")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (cycle, company) = row?;
        at.entry(cycle).or_default().push(company);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, first_day, last_day, self_due, manager_due, created_by FROM review_cycle ORDER BY id DESC",
    )?;
    let mut out = Vec::new();
    for row in stmt.query_map([], |r| Ok((cycle_row(r)?, r.get::<_, String>(6)?)))? {
        let (c, by) = row?;
        let seen = by == ctx.actor
            || at
                .get(&c.id)
                .is_some_and(|cs| cs.iter().any(|x| reach.contains(x)));
        if seen {
            out.push(c);
            if out.len() == 50 {
                break;
            }
        }
    }
    Ok(out)
}

fn cycle_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Cycle> {
    Ok(Cycle {
        id: r.get(0)?,
        name: r.get(1)?,
        first_day: r.get(2)?,
        last_day: r.get(3)?,
        self_due: r.get(4)?,
        manager_due: r.get(5)?,
    })
}

const SUMMARY: &str =
    "SELECT v.id, v.cycle_id, v.person_id, p.display_name, v.company_id, v.place_id,
        v.reviewer_id, rp.display_name, v.step, v.self_at_ns IS NOT NULL, v.mgr_at_ns IS NOT NULL,
        (SELECT CAST(round(avg(rating) * 10) AS INTEGER) FROM perf_rating WHERE review_id = v.id)
     FROM perf_review v JOIN person p ON p.id = v.person_id
     LEFT JOIN person rp ON rp.id = v.reviewer_id";

fn summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Summary> {
    let step = Step::from_key(&r.get::<_, String>(8)?);
    let avg: Option<i64> = r.get(11)?;
    Ok(Summary {
        id: r.get(0)?,
        cycle_id: r.get(1)?,
        person_id: r.get(2)?,
        person_name: r.get(3)?,
        company_id: r.get(4)?,
        place_id: r.get(5)?,
        reviewer_id: r.get(6)?,
        reviewer_name: r.get(7)?,
        step,
        self_sent: r.get(9)?,
        manager_drafted: r.get(10)?,
        rating_x10: if step == Step::Open {
            None
        } else {
            avg.map(|a| a as u32)
        },
        mine_to_write: false,
    })
}

/// Who the caller is for one review.
struct Role {
    me: Option<i64>,
    reads: bool,
    hr: bool,
}

impl Role {
    fn of(conn: &Connection, ctx: &Ctx, s: &Summary, grants: &[access::Grant]) -> CoreResult<Role> {
        let at = s.place_id.unwrap_or(s.company_id);
        Ok(Role {
            me: me(conn, ctx)?,
            reads: access::grants_allow(grants, cap::PEOPLE_READ, &access::ancestors(conn, at)?),
            hr: access::grants_allow(
                grants,
                cap::PEOPLE_PERSONAL_READ,
                &access::ancestors(conn, s.company_id)?,
            ),
        })
    }
    fn is_person(&self, s: &Summary) -> bool {
        self.me == Some(s.person_id)
    }
    fn is_reviewer(&self, s: &Summary) -> bool {
        self.me.is_some() && self.me == s.reviewer_id
    }
    /// The reviewer, or HR when the review has no reviewer who can act.
    fn writes(&self, s: &Summary) -> bool {
        !self.is_person(s) && (self.is_reviewer(s) || (s.reviewer_id.is_none() && self.hr))
    }
}

/// The team view of one cycle: reviews the caller writes, plus every review at
/// places where they hold `people.read`. The caller's own review shows only
/// once signed.
pub fn team(conn: &Connection, ctx: &Ctx, cycle_id: i64) -> CoreResult<Vec<Summary>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied("needs a role in this business".into()));
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SUMMARY} WHERE v.cycle_id = ?1 ORDER BY lower(p.display_name), v.id"
    ))?;
    let all = stmt
        .query_map([cycle_id], summary_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for mut s in all {
        let role = Role::of(conn, ctx, &s, &grants)?;
        let mine = role.is_person(&s);
        if mine && s.step == Step::Open {
            continue;
        }
        if !(mine || role.reads || role.is_reviewer(&s)) {
            continue;
        }
        s.mine_to_write = role.writes(&s);
        out.push(s);
    }
    Ok(out)
}

fn load(conn: &Connection, id: i64) -> CoreResult<Summary> {
    conn.query_row(&format!("{SUMMARY} WHERE v.id = ?1"), [id], summary_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("review {id}")))
}

/// One review, with the copies of its text the caller's key opens. Audited as
/// a view when any text is returned.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Review> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut s = load(conn, id)?;
    let role = Role::of(conn, ctx, &s, &grants)?;
    let person = role.is_person(&s);
    let reviewer = role.is_reviewer(&s);
    if !(person || reviewer || role.reads || role.hr) {
        return Err(CoreError::NotFound(format!("review {id}")));
    }
    s.mine_to_write = role.writes(&s);
    let opens_with = if reviewer {
        Opener::Reviewer
    } else if person {
        Opener::Person
    } else if role.hr {
        Opener::Hr
    } else {
        Opener::Nothing
    };
    let col = match opens_with {
        Opener::Hr => "hr",
        Opener::Person => "person",
        Opener::Reviewer => "reviewer",
        Opener::Nothing => "",
    };
    let (mut self_text, mut manager_text, mut reply_text, sealed_v, signed_at, ack_at, cycle_id) =
        conn.query_row(
            &format!(
                "SELECT {c}, {m}, {r}, hr_version, signed_at_ns, acknowledged_at_ns, cycle_id
                 FROM perf_review WHERE id = ?1",
                c = if col.is_empty() {
                    "NULL".into()
                } else {
                    format!("self_{col}")
                },
                m = if col.is_empty() {
                    "NULL".into()
                } else {
                    format!("mgr_{col}")
                },
                r = if col.is_empty() {
                    "NULL".into()
                } else {
                    format!("reply_{col}")
                },
            ),
            [id],
            |r| {
                Ok((
                    r.get::<_, Option<Vec<u8>>>(0)?,
                    r.get::<_, Option<Vec<u8>>>(1)?,
                    r.get::<_, Option<Vec<u8>>>(2)?,
                    r.get::<_, i64>(3)? as u32,
                    r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                    r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                    r.get::<_, i64>(6)?,
                ))
            },
        )?;
    let hidden_from_person = person && !reviewer && s.step == Step::Open;
    if hidden_from_person {
        manager_text = None;
        reply_text = None;
    }
    let ratings = if hidden_from_person {
        Vec::new()
    } else {
        let mut stmt = conn.prepare_cached(
            "SELECT area_id, rating FROM perf_rating WHERE review_id = ?1 ORDER BY area_id",
        )?;
        let v = stmt
            .query_map([id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u8))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    if opens_with == Opener::Nothing {
        self_text = None;
        manager_text = None;
        reply_text = None;
    }
    if self_text.is_some() || manager_text.is_some() || reply_text.is_some() {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("people.review_view")
                .node(s.company_id)
                .record(&format!("perf_review:{id}")),
        )?;
    }
    let cycle = conn.query_row(
        "SELECT id, name, first_day, last_day, self_due, manager_due FROM review_cycle WHERE id = ?1",
        [cycle_id],
        cycle_row,
    )?;
    Ok(Review {
        hr_version: sensitive::version(conn, s.company_id)?,
        summary: s,
        cycle,
        areas: active_areas(conn)?,
        ratings,
        opens_with,
        sealed_hr_version: sealed_v,
        self_text,
        manager_text,
        reply_text,
        signed_at_ns: signed_at,
        acknowledged_at_ns: ack_at,
    })
}

fn hr_current(conn: &Connection, s: &Summary, hr_version: u32) -> CoreResult<()> {
    if hr_version != sensitive::version(conn, s.company_id)? {
        return Err(CoreError::Invalid(
            "the HR key changed; reload and try again".into(),
        ));
    }
    Ok(())
}

/// The person sends (or changes) their self review while the review is open.
pub fn save_self(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    hr_version: u32,
    text: &Sealed3,
) -> CoreResult<()> {
    let s = load(conn, id)?;
    if me(conn, ctx)? != Some(s.person_id) {
        return Err(CoreError::NotFound(format!("review {id}")));
    }
    if s.step != Step::Open {
        return Err(CoreError::Invalid(
            "this review is signed; add a reply instead".into(),
        ));
    }
    hr_current(conn, &s, hr_version)?;
    check_sealed(text)?;
    conn.execute(
        "UPDATE perf_review SET self_hr = ?2, self_person = ?3, self_reviewer = ?4, self_at_ns = ?5,
             hr_version = ?6, updated_by = ?7, updated_at_ns = ?5 WHERE id = ?1",
        rusqlite::params![id, &text.hr, &text.person, &text.reviewer, ctx.now_ns as i64, hr_version as i64, &ctx.actor],
    )?;
    tasks::finish_record(conn, ctx, &format!("perf_self:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.review_self")
            .node(s.company_id)
            .record(&format!("perf_review:{id}"))
            .after(&text.hr),
    )?;
    Ok(())
}

/// What the reviewer saves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagerInput {
    pub hr_version: u32,
    pub ratings: Vec<(i64, u8)>,
    pub text: Sealed3,
    /// Sign off: locks the review and shows it to the person.
    pub sign: bool,
    /// Required to change a signed review.
    pub reason: Option<String>,
}

/// The reviewer saves a draft or signs off. A signed review changes only with
/// a reason, and stays signed.
pub fn save_manager(conn: &Connection, ctx: &Ctx, id: i64, input: &ManagerInput) -> CoreResult<()> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let s = load(conn, id)?;
    let role = Role::of(conn, ctx, &s, &grants)?;
    if role.is_person(&s) {
        return Err(CoreError::Denied("nobody reviews themselves".into()));
    }
    if !role.writes(&s) {
        return Err(CoreError::Denied(
            "only this person's reviewer writes their review".into(),
        ));
    }
    hr_current(conn, &s, input.hr_version)?;
    check_sealed(&input.text)?;
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if s.step != Step::Open {
        match reason {
            Some(r) if r.chars().count() <= MAX_REASON => {}
            Some(_) => {
                return Err(CoreError::Invalid(format!(
                    "a reason is up to {MAX_REASON} characters"
                )))
            }
            None => {
                return Err(CoreError::Invalid(
                    "say why you are changing a signed review".into(),
                ))
            }
        }
    }
    let areas = active_areas(conn)?;
    for (area, rating) in &input.ratings {
        if !(1..=5).contains(rating) {
            return Err(CoreError::Invalid("a rating is 1 to 5".into()));
        }
        if !areas.iter().any(|a| a.id == *area) {
            return Err(CoreError::Invalid("rate only the listed areas".into()));
        }
    }
    let signing = input.sign || s.step != Step::Open;
    if signing
        && !areas
            .iter()
            .all(|a| input.ratings.iter().any(|(x, _)| *x == a.id))
    {
        return Err(CoreError::Invalid(
            "rate every area before signing off".into(),
        ));
    }
    conn.execute("DELETE FROM perf_rating WHERE review_id = ?1", [id])?;
    for (area, rating) in &input.ratings {
        conn.execute(
            "INSERT INTO perf_rating (review_id, area_id, rating) VALUES (?1, ?2, ?3)",
            rusqlite::params![id, area, *rating as i64],
        )?;
    }
    let now = ctx.now_ns as i64;
    conn.execute(
        "UPDATE perf_review SET mgr_hr = ?2, mgr_person = ?3, mgr_reviewer = ?4, mgr_at_ns = ?5,
             hr_version = ?6, updated_by = ?7, updated_at_ns = ?5 WHERE id = ?1",
        rusqlite::params![
            id,
            &input.text.hr,
            &input.text.person,
            &input.text.reviewer,
            now,
            input.hr_version as i64,
            &ctx.actor
        ],
    )?;
    let action = if s.step != Step::Open {
        "people.review_change"
    } else if input.sign {
        conn.execute(
            "UPDATE perf_review SET step = 'signed', signed_at_ns = ?2 WHERE id = ?1",
            rusqlite::params![id, now],
        )?;
        tasks::finish_record(conn, ctx, &format!("perf_review:{id}"))?;
        tasks::finish_record(conn, ctx, &format!("perf_self:{id}"))?;
        let principal: Option<String> = conn
            .query_row(
                "SELECT principal FROM person WHERE id = ?1",
                [s.person_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(p) = principal {
            tasks::assign(
                conn,
                ctx,
                &p,
                "Read your review and acknowledge it",
                &format!("perf_ack:{id}"),
                s.place_id.or(Some(s.company_id)),
                None,
            )?;
        }
        "people.review_sign"
    } else {
        "people.review_draft"
    };
    let mut ev = audit::Event::ok(action)
        .node(s.company_id)
        .record(&format!("perf_review:{id}"))
        .after(&input.text.hr);
    if let Some(r) = reason {
        ev = ev.before(r.as_bytes());
    }
    audit::record(conn, ctx, &ev)?;
    Ok(())
}

/// The person replies to a signed review (optional) and acknowledges it.
pub fn acknowledge(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    hr_version: u32,
    reply: Option<&Sealed3>,
) -> CoreResult<()> {
    let s = load(conn, id)?;
    if me(conn, ctx)? != Some(s.person_id) {
        return Err(CoreError::NotFound(format!("review {id}")));
    }
    if s.step == Step::Open {
        return Err(CoreError::Invalid("this review isn't signed yet".into()));
    }
    if let Some(r) = reply {
        hr_current(conn, &s, hr_version)?;
        check_sealed(r)?;
        conn.execute(
            "UPDATE perf_review SET reply_hr = ?2, reply_person = ?3, reply_reviewer = ?4 WHERE id = ?1",
            rusqlite::params![id, &r.hr, &r.person, &r.reviewer],
        )?;
    }
    conn.execute(
        "UPDATE perf_review SET step = 'acknowledged', acknowledged_at_ns = coalesce(acknowledged_at_ns, ?2),
             updated_by = ?3, updated_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64, &ctx.actor],
    )?;
    tasks::finish_record(conn, ctx, &format!("perf_ack:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.review_ack")
            .node(s.company_id)
            .record(&format!("perf_review:{id}")),
    )?;
    Ok(())
}

/// The caller's own reviews, newest first (signed ones and the open one they
/// write a self review for).
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Summary>> {
    let Some(me) = me(conn, ctx)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{SUMMARY} WHERE v.person_id = ?1 ORDER BY v.cycle_id DESC LIMIT 20"
    ))?;
    let out = stmt
        .query_map([me], summary_row)?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

#[cfg(test)]
mod tests;
