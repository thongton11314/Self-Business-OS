//! Time-off requests from staff (#396; decision 0046 Q4, mockup board 51).
//!
//! A person in the team directory asks for days off: first and last day,
//! vacation, sick or unpaid, hours per day and an optional note. Whoever may
//! approve time at their job's place (their manager), HR at the company, or the
//! manager named on their job approves it or sends it back with a reason;
//! nobody decides their own. The person can cancel while it waits.
//!
//! Approving vacation or sick days adds payroll time off (#275) to each pay
//! period the request falls in, weekdays only, so a request into an approved
//! period is refused. Unpaid days are kept here only. No balances or accruals.
//!
//! The named manager gets a task pointing at `time_off:<id>`; it is finished
//! when the request is decided or cancelled. Every step is audited.

use crate::access::{self, cap};
use crate::payroll::{self, TimeOffKind};
use crate::{audit, localtime, people, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

/// The longest request, first to last day.
pub const MAX_SPAN_DAYS: i64 = 31;
/// How far back a request may start (sick days are often asked for after).
pub const MAX_DAYS_BACK: i64 = 30;
/// How far ahead a request may end.
pub const MAX_DAYS_AHEAD: i64 = 366;
/// Waiting requests one person can have.
pub const MAX_WAITING: i64 = 20;
pub const MAX_NOTE: usize = 200;
pub const MIN_MINUTES_PER_DAY: i64 = 15;
pub const MAX_MINUTES_PER_DAY: i64 = 12 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vacation,
    Sick,
    Unpaid,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Vacation => "vacation",
            Kind::Sick => "sick",
            Kind::Unpaid => "unpaid",
        }
    }
    fn from_key(k: &str) -> Kind {
        match k {
            "sick" => Kind::Sick,
            "unpaid" => Kind::Unpaid,
            _ => Kind::Vacation,
        }
    }
    fn payroll(self) -> Option<TimeOffKind> {
        match self {
            Kind::Vacation => Some(TimeOffKind::Vacation),
            Kind::Sick => Some(TimeOffKind::Sick),
            Kind::Unpaid => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Approved,
    SentBack,
    Cancelled,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Waiting => "waiting",
            Status::Approved => "approved",
            Status::SentBack => "sent_back",
            Status::Cancelled => "cancelled",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "sent_back" => Status::SentBack,
            "cancelled" => Status::Cancelled,
            _ => Status::Waiting,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub first_day: String,
    pub last_day: String,
    pub kind: Kind,
    pub minutes_per_day: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub company_id: i64,
    pub place_id: i64,
    pub first_day: String,
    pub last_day: String,
    pub kind: Kind,
    pub minutes_per_day: i64,
    /// Weekdays in the range: what payroll counts.
    pub weekdays: i64,
    pub note: String,
    pub status: Status,
    pub requested_at_ns: u64,
    pub decided_by_name: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub reason: Option<String>,
}

const SELECT: &str =
    "SELECT r.id, r.person_id, p.display_name, r.company_id, r.place_id, r.first_day,
        r.last_day, r.kind, r.minutes_per_day, r.note, r.status, r.requested_at_ns,
        (SELECT display_name FROM person WHERE principal = r.decided_by), r.decided_at_ns, r.reason
     FROM time_off_request r JOIN person p ON p.id = r.person_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Request> {
    let first: String = r.get(5)?;
    let last: String = r.get(6)?;
    Ok(Request {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        company_id: r.get(3)?,
        place_id: r.get(4)?,
        weekdays: weekdays(&first, &last),
        first_day: first,
        last_day: last,
        kind: Kind::from_key(&r.get::<_, String>(7)?),
        minutes_per_day: r.get(8)?,
        note: r.get(9)?,
        status: Status::from_key(&r.get::<_, String>(10)?),
        requested_at_ns: r.get::<_, i64>(11)? as u64,
        decided_by_name: r.get(12)?,
        decided_at_ns: r.get::<_, Option<i64>>(13)?.map(|v| v as u64),
        reason: r.get(14)?,
    })
}

fn get(conn: &Connection, id: i64) -> CoreResult<Request> {
    conn.query_row(&format!("{SELECT} WHERE r.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("time off request {id}")))
}

/// Monday to Friday days from `first` to `last`.
pub fn weekdays(first: &str, last: &str) -> i64 {
    match (localtime::day_number(first), localtime::day_number(last)) {
        (Some(a), Some(b)) if b >= a => {
            (a..=b).filter(|d| localtime::weekday(*d) < 5).count() as i64
        }
        _ => 0,
    }
}

fn date(d: &str) -> CoreResult<i64> {
    let bad = || CoreError::Invalid(format!("{d} is not a date (YYYY-MM-DD)"));
    if d.len() != 10 || localtime::add_days(d, 0).as_deref() != Some(d) {
        return Err(bad());
    }
    localtime::day_number(d).ok_or_else(bad)
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

/// The caller's person id and the job the request belongs to.
fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<(i64, people::Job)> {
    signed_in(ctx)?;
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let (id, _, jobs) =
        people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.ok_or_else(|| {
            CoreError::Invalid("you are not in the team directory yet; ask HR to add you".into())
        })?;
    let job = jobs
        .into_iter()
        .next()
        .ok_or_else(|| CoreError::Invalid("you have no current job; ask HR".into()))?;
    Ok((id, job))
}

fn today(conn: &Connection, company: i64, now_ns: u64) -> CoreResult<i64> {
    let tz: String = conn
        .query_row("SELECT time_zone FROM node WHERE id = ?1", [company], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_else(|| "UTC".into());
    Ok(localtime::day_number(&localtime::local_date(now_ns, &tz)).unwrap_or(0))
}

fn manager_principal(conn: &Connection, person: i64, company: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT m.principal FROM job j JOIN person m ON m.id = j.manager_id
             WHERE j.person_id = ?1 AND j.company_id = ?2 AND j.end_date IS NULL AND m.principal IS NOT NULL
             ORDER BY j.id LIMIT 1",
            params![person, company],
            |r| r.get(0),
        )
        .optional()?)
}

fn digest(r: &Request) -> String {
    format!(
        "{}..{}|{}|{}|{}",
        r.first_day,
        r.last_day,
        r.kind.key(),
        r.minutes_per_day,
        r.status.key()
    )
}

/// Asks for time off. Returns the request id.
pub fn request(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<i64> {
    let (person, job) = me(conn, ctx)?;
    let (a, b) = (date(&input.first_day)?, date(&input.last_day)?);
    if b < a {
        return Err(CoreError::Invalid(
            "the last day is before the first day".into(),
        ));
    }
    if b - a + 1 > MAX_SPAN_DAYS {
        return Err(CoreError::Invalid(format!(
            "ask for up to {MAX_SPAN_DAYS} days at a time"
        )));
    }
    let today = today(conn, job.company_id, ctx.now_ns)?;
    if a < today - MAX_DAYS_BACK || b > today + MAX_DAYS_AHEAD {
        return Err(CoreError::Invalid(format!(
            "pick days from {MAX_DAYS_BACK} days ago to a year ahead"
        )));
    }
    if !(MIN_MINUTES_PER_DAY..=MAX_MINUTES_PER_DAY).contains(&input.minutes_per_day) {
        return Err(CoreError::Invalid(
            "hours per day are from a quarter hour to 12 hours".into(),
        ));
    }
    if input.kind != Kind::Unpaid && weekdays(&input.first_day, &input.last_day) == 0 {
        return Err(CoreError::Invalid(
            "paid time off counts weekdays: pick at least one".into(),
        ));
    }
    let note = input.note.trim();
    if note.chars().count() > MAX_NOTE || note.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "a note is up to {MAX_NOTE} characters on one line"
        )));
    }
    let waiting: i64 = conn.query_row(
        "SELECT COUNT(*) FROM time_off_request WHERE person_id = ?1 AND status = 'waiting'",
        [person],
        |r| r.get(0),
    )?;
    if waiting >= MAX_WAITING {
        return Err(CoreError::Invalid(
            "you have too many requests waiting; cancel one first".into(),
        ));
    }
    let overlap: Option<i64> = conn
        .query_row(
            "SELECT id FROM time_off_request WHERE person_id = ?1 AND status IN ('waiting', 'approved')
               AND first_day <= ?3 AND last_day >= ?2 LIMIT 1",
            params![person, input.first_day, input.last_day],
            |r| r.get(0),
        )
        .optional()?;
    if overlap.is_some() {
        return Err(CoreError::Invalid(
            "you already asked for some of these days".into(),
        ));
    }
    let place = job.location_id.unwrap_or(job.company_id);
    conn.execute(
        "INSERT INTO time_off_request (person_id, company_id, place_id, first_day, last_day, kind,
             minutes_per_day, note, status, requested_by, requested_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'waiting', ?9, ?10)",
        params![
            person,
            job.company_id,
            place,
            input.first_day,
            input.last_day,
            input.kind.key(),
            input.minutes_per_day,
            note,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let r = get(conn, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time_off.request")
            .node(place)
            .record(&format!("time_off:{id}"))
            .after(digest(&r).as_bytes()),
    )?;
    if let Some(m) = manager_principal(conn, person, job.company_id)? {
        if m != ctx.actor {
            tasks::assign(
                conn,
                ctx,
                &m,
                &format!(
                    "Time off from {}: {} to {}",
                    r.person_name, r.first_day, r.last_day
                ),
                &format!("time_off:{id}"),
                Some(place),
                None,
            )?;
        }
    }
    Ok(id)
}

/// The caller's own requests that end within the last year or later, newest first.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Request>> {
    signed_in(ctx)?;
    let Some((person, _, jobs)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Vec::new());
    };
    let company = jobs.first().map(|j| j.company_id).unwrap_or(0);
    let since = localtime::civil_from_days(today(conn, company, ctx.now_ns)? - 365);
    let since = format!("{:04}-{:02}-{:02}", since.0, since.1, since.2);
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE r.person_id = ?1 AND r.last_day >= ?2 ORDER BY r.first_day DESC, r.id DESC"
    ))?;
    let out = stmt
        .query_map(params![person, since], row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

/// Cancels one of the caller's waiting requests.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let r = get(conn, id)?;
    let mine = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == r.person_id);
    if !mine {
        return Err(CoreError::NotFound(format!("time off request {id}")));
    }
    if r.status != Status::Waiting {
        return Err(CoreError::Invalid(
            "only a waiting request can be cancelled".into(),
        ));
    }
    conn.execute(
        "UPDATE time_off_request SET status = 'cancelled', decided_by = ?2, decided_at_ns = ?3 WHERE id = ?1",
        params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("time_off:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time_off.cancel")
            .node(r.place_id)
            .record(&format!("time_off:{id}"))
            .before(digest(&r).as_bytes()),
    )?;
    Ok(())
}

/// May the caller decide this request? Never their own.
fn may_decide(
    conn: &Connection,
    ctx: &Ctx,
    grants: &[access::Grant],
    r: &Request,
) -> CoreResult<bool> {
    let own = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == r.person_id);
    if own {
        return Ok(false);
    }
    if access::grants_allow(
        grants,
        cap::TIME_APPROVE,
        &access::ancestors(conn, r.place_id)?,
    ) || access::grants_allow(
        grants,
        cap::PEOPLE_MANAGE,
        &access::ancestors(conn, r.company_id)?,
    ) {
        return Ok(true);
    }
    Ok(!grants.is_empty()
        && manager_principal(conn, r.person_id, r.company_id)?.as_deref()
            == Some(ctx.actor.as_str()))
}

/// Waiting requests the caller may decide, oldest first.
pub fn to_decide(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Request>> {
    signed_in(ctx)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE r.status = 'waiting' ORDER BY r.requested_at_ns, r.id"
    ))?;
    let all = stmt.query_map([], row)?.collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for r in all {
        if may_decide(conn, ctx, &grants, &r)? {
            out.push(r);
        }
    }
    Ok(out)
}

/// Approves a waiting request (adding payroll time off for paid kinds) or sends
/// it back with a reason.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    approve: bool,
    reason: &str,
) -> CoreResult<()> {
    signed_in(ctx)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let r = get(conn, id)?;
    if !may_decide(conn, ctx, &grants, &r)? {
        return Err(CoreError::Denied(format!("time off request {id}")));
    }
    if r.status != Status::Waiting {
        return Err(CoreError::Invalid(
            "this request was already decided".into(),
        ));
    }
    let reason = reason.trim();
    if reason.chars().count() > MAX_NOTE || reason.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "a reason is up to {MAX_NOTE} characters on one line"
        )));
    }
    if !approve && reason.is_empty() {
        return Err(CoreError::Invalid("say why it's sent back".into()));
    }
    if approve {
        if let Some(kind) = r.kind.payroll() {
            let note = if r.note.is_empty() {
                format!("Request {id}")
            } else {
                format!("Request {id}: {}", r.note)
            };
            let note: String = note.chars().take(payroll::MAX_TIME_OFF_NOTE).collect();
            payroll::add_requested_time_off(
                conn,
                ctx,
                r.company_id,
                r.person_id,
                &r.first_day,
                &r.last_day,
                kind,
                r.minutes_per_day,
                &note,
                id,
            )?;
        }
    }
    let status = if approve {
        Status::Approved
    } else {
        Status::SentBack
    };
    conn.execute(
        "UPDATE time_off_request SET status = ?2, decided_by = ?3, decided_at_ns = ?4, reason = ?5 WHERE id = ?1",
        params![
            id,
            status.key(),
            ctx.actor,
            ctx.now_ns as i64,
            (!reason.is_empty()).then_some(reason)
        ],
    )?;
    tasks::finish_record(conn, ctx, &format!("time_off:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if approve {
            "time_off.approve"
        } else {
            "time_off.send_back"
        })
        .node(r.place_id)
        .record(&format!("time_off:{id}"))
        .before(digest(&r).as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::fixture::{give, sample, Sample, ADMIN, HR, MANAGER, OWNER};
    use crate::payroll::{set_schedule, Schedule, ScheduleKind};
    use crate::people::{JobInput, PersonInput};

    const ANN: &str = "aaaaa-aaaaa";
    const MAI: &str = "ccccc-ccccc";
    const BEN: &str = "bbbbb-bbbbb";
    /// Monday 2026-12-07, 06:00 UTC (midnight in Chicago).
    const MON: u64 = (20_794 * 86_400 + 6 * 3_600) * 1_000_000_000;

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: MON,
        }
    }

    fn person(s: &Sample, name: &str, who: &str, manager: Option<i64>) -> i64 {
        people::save_person(
            &s.conn,
            &at(HR),
            &PersonInput {
                id: None,
                display_name: name.into(),
                work_email: None,
                work_phone: None,
                principal: Some(who.into()),
                personal: None,
            },
            Some(&JobInput {
                id: None,
                person_id: 0,
                company_id: s.company_a,
                location_id: Some(s.location_1),
                job_title_id: None,
                manager_id: manager,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            }),
        )
        .unwrap()
    }

    /// Ann (staff) reports to Mai (location manager); Ben is staff too.
    fn setup() -> (Sample, i64) {
        let s = sample();
        give(
            &s.conn,
            MANAGER,
            ANN,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        give(
            &s.conn,
            MANAGER,
            BEN,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        let mai = person(&s, "Mai", MAI, None);
        let ann = person(&s, "Ann", ANN, Some(mai));
        person(&s, "Ben", BEN, None);
        set_schedule(
            &s.conn,
            &at(OWNER),
            s.company_a,
            &Schedule {
                kind: ScheduleKind::Weekly,
                anchor_date: Some("2026-11-02".into()),
            },
        )
        .unwrap();
        (s, ann)
    }

    fn input(first: &str, last: &str, kind: Kind) -> Input {
        Input {
            first_day: first.into(),
            last_day: last.into(),
            kind,
            minutes_per_day: 480,
            note: "Family trip".into(),
        }
    }

    fn open_tasks(s: &Sample, who: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND record LIKE 'time_off:%' AND done_at_ns IS NULL",
                [who],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn counts_weekdays_only() {
        assert_eq!(weekdays("2026-12-14", "2026-12-20"), 5);
        assert_eq!(weekdays("2026-12-19", "2026-12-20"), 0);
        assert_eq!(weekdays("2026-12-20", "2026-12-14"), 0);
    }

    #[test]
    fn approved_vacation_lands_in_payroll_per_period_and_tells_the_person() {
        let (s, ann) = setup();
        // Friday to the next Tuesday: two weekly periods, 1 + 2 weekdays.
        let id = request(
            &s.conn,
            &at(ANN),
            &input("2026-12-18", "2026-12-22", Kind::Vacation),
        )
        .unwrap();
        assert_eq!(open_tasks(&s, MAI), 1);
        assert_eq!(to_decide(&s.conn, &at(MAI)).unwrap().len(), 1);
        assert!(
            to_decide(&s.conn, &at(ANN)).unwrap().is_empty(),
            "never your own"
        );
        assert!(to_decide(&s.conn, &at(BEN)).unwrap().is_empty());
        decide(&s.conn, &at(MAI), id, true, "").unwrap();
        let rows: Vec<(String, i64, i64, String)> = s
            .conn
            .prepare("SELECT period_start, person_id, minutes, kind FROM payroll_time_off WHERE request_id = ?1 ORDER BY period_start")
            .unwrap()
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            vec![
                ("2026-12-14".into(), ann, 480, "vacation".into()),
                ("2026-12-21".into(), ann, 960, "vacation".into())
            ]
        );
        let mine = mine(&s.conn, &at(ANN)).unwrap();
        assert_eq!(mine[0].status, Status::Approved);
        assert_eq!(mine[0].decided_by_name.as_deref(), Some("Mai"));
        assert_eq!(mine[0].weekdays, 3);
        assert_eq!(open_tasks(&s, MAI), 0);
        assert!(
            decide(&s.conn, &at(MAI), id, true, "").is_err(),
            "decided once"
        );
    }

    #[test]
    fn unpaid_days_stay_out_of_payroll_and_hr_can_decide() {
        let (s, _) = setup();
        let id = request(
            &s.conn,
            &at(ANN),
            &input("2026-12-14", "2026-12-15", Kind::Unpaid),
        )
        .unwrap();
        decide(&s.conn, &at(HR), id, true, "").unwrap();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM payroll_time_off", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn sending_back_needs_a_reason_and_the_person_sees_it() {
        let (s, _) = setup();
        let id = request(
            &s.conn,
            &at(ANN),
            &input("2026-12-14", "2026-12-14", Kind::Sick),
        )
        .unwrap();
        assert!(decide(&s.conn, &at(MAI), id, false, " ").is_err());
        decide(&s.conn, &at(MAI), id, false, "We're short that day").unwrap();
        let r = &mine(&s.conn, &at(ANN)).unwrap()[0];
        assert_eq!(r.status, Status::SentBack);
        assert_eq!(r.reason.as_deref(), Some("We're short that day"));
    }

    #[test]
    fn only_the_person_cancels_and_only_while_waiting() {
        let (s, _) = setup();
        let id = request(
            &s.conn,
            &at(ANN),
            &input("2026-12-14", "2026-12-14", Kind::Vacation),
        )
        .unwrap();
        assert!(cancel(&s.conn, &at(BEN), id).is_err());
        cancel(&s.conn, &at(ANN), id).unwrap();
        assert_eq!(open_tasks(&s, MAI), 0);
        assert!(cancel(&s.conn, &at(ANN), id).is_err());
        assert!(decide(&s.conn, &at(MAI), id, true, "").is_err());
    }

    #[test]
    fn refuses_bad_requests() {
        let (s, _) = setup();
        let ann = at(ANN);
        let bad = |i: Input| request(&s.conn, &ann, &i).unwrap_err().to_string();
        assert!(bad(input("2026-12-15", "2026-12-14", Kind::Vacation)).contains("before"));
        assert!(bad(input("2026-12-14", "2027-01-31", Kind::Vacation)).contains("31 days"));
        assert!(bad(input("2026-10-01", "2026-10-02", Kind::Vacation)).contains("days ago"));
        assert!(bad(input("2026-12-19", "2026-12-20", Kind::Vacation)).contains("weekday"));
        assert!(bad(input("2026-02-31", "2026-03-01", Kind::Vacation)).contains("not a date"));
        let mut long = input("2026-12-14", "2026-12-14", Kind::Vacation);
        long.minutes_per_day = 13 * 60;
        assert!(bad(long).contains("12 hours"));
        request(
            &s.conn,
            &ann,
            &input("2026-12-14", "2026-12-16", Kind::Vacation),
        )
        .unwrap();
        assert!(bad(input("2026-12-16", "2026-12-18", Kind::Sick)).contains("already"));
        assert!(request(
            &s.conn,
            &at(crate::fixture::STRANGER),
            &input("2026-12-14", "2026-12-14", Kind::Vacation)
        )
        .is_err());
    }

    #[test]
    fn a_request_into_an_approved_pay_period_is_refused_on_approval() {
        let (s, _) = setup();
        let id = request(
            &s.conn,
            &at(ANN),
            &input("2026-12-07", "2026-12-08", Kind::Vacation),
        )
        .unwrap();
        s.conn
            .execute(
                "INSERT INTO payroll_period (company_id, start_date, end_date, status, approved_by, approved_at_ns)
                 VALUES (?1, '2026-12-07', '2026-12-13', 'approved', ?2, 1)",
                rusqlite::params![s.company_a, OWNER],
            )
            .unwrap();
        let err = decide(&s.conn, &at(MAI), id, true, "")
            .unwrap_err()
            .to_string();
        assert!(err.contains("approved"), "{err}");
        assert_eq!(mine(&s.conn, &at(ANN)).unwrap()[0].status, Status::Waiting);
    }
}
