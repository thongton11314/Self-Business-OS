//! Repeating bills (#299; board 29, decision 0036).
//!
//! A schedule holds a vendor, a place and lines. On each date the hourly
//! timer ([`run_due`]) enters the bill as whoever set the schedule up, sends it
//! for approval and gives them a task: it is never posted on its own
//! (decision 0016), so the usual approval limits apply and the amount can be
//! changed before approval.
//!
//! - Every week, month, quarter or year from the first date. A 29th to 31st
//!   falls on the last day of shorter months.
//! - Paused schedules skip their dates: resuming starts at the next date, with
//!   no backfill. After downtime the timer enters at most one missed date.
//! - A date in a closed month is moved to the first day of the next open month,
//!   and the bill's memo says so.
//! - An archived vendor or account pauses the schedule with a task.

use rusqlite::{Connection, OptionalExtension};

use crate::access::{self, cap};
use crate::localtime::{civil_from_days, day_number, days_from_civil};
use crate::{audit, bills, localtime, period, tasks, CoreError, CoreResult, Ctx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    Week,
    Month,
    Quarter,
    Year,
}

impl Every {
    pub fn key(self) -> &'static str {
        match self {
            Every::Week => "week",
            Every::Month => "month",
            Every::Quarter => "quarter",
            Every::Year => "year",
        }
    }
    fn from_key(k: &str) -> Every {
        match k {
            "week" => Every::Week,
            "quarter" => Every::Quarter,
            "year" => Every::Year,
            _ => Every::Month,
        }
    }
    fn months(self) -> Option<i64> {
        match self {
            Every::Week => None,
            Every::Month => Some(1),
            Every::Quarter => Some(3),
            Every::Year => Some(12),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ends {
    Never,
    After(i64),
    On(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Paused,
    Stopped,
    Ended,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            State::Active => "active",
            State::Paused => "paused",
            State::Stopped => "stopped",
            State::Ended => "ended",
        }
    }
    fn from_key(k: &str) -> State {
        match k {
            "paused" => State::Paused,
            "stopped" => State::Stopped,
            "ended" => State::Ended,
            _ => State::Active,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatInput {
    pub legal_entity_id: i64,
    pub vendor_id: i64,
    pub unit_id: i64,
    pub memo: Option<String>,
    pub lines: Vec<bills::Line>,
    pub every: Every,
    /// The first bill date, YYYY-MM-DD.
    pub start_on: String,
    pub ends: Ends,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub id: i64,
    pub legal_entity_id: i64,
    pub vendor_id: i64,
    pub vendor_name: String,
    pub unit_id: i64,
    pub memo: Option<String>,
    pub lines: Vec<bills::Line>,
    pub total_cents: i64,
    pub every: Every,
    pub start_on: String,
    pub ends: Ends,
    /// Bills entered so far.
    pub made: i64,
    /// None once stopped or ended.
    pub next_on: Option<String>,
    pub state: State,
    pub paused_reason: Option<String>,
    pub last_bill_id: Option<i64>,
    pub created_by: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Resume,
    Stop,
}

const MAX_LINES: usize = 50;
const MAX_PER_COMPANY: i64 = 200;

fn valid_date(d: &str) -> CoreResult<i64> {
    day_number(d)
        .filter(|_| d.len() == 10)
        .ok_or_else(|| CoreError::Invalid(format!("dates are YYYY-MM-DD, got {d}")))
}

fn ymd(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_in_month(y: i64, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

/// The `k`th date (from 0) of a schedule that starts on `start`.
pub fn occurrence(start: &str, every: Every, k: i64) -> Option<String> {
    let s = day_number(start)?;
    let Some(step) = every.months() else {
        return Some(ymd(s + 7 * k));
    };
    let (y, m, d) = civil_from_days(s);
    let months = (y * 12 + m as i64 - 1) + step * k;
    let (yy, mm) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
    let dd = d.min(days_in_month(yy, mm));
    Some(ymd(days_from_civil(yy, mm, dd)))
}

/// The index of the first date on or after `on`.
fn first_index_on_or_after(start: &str, every: Every, on: &str) -> CoreResult<i64> {
    let (s, x) = (valid_date(start)?, valid_date(on)?);
    if x <= s {
        return Ok(0);
    }
    // A lower bound: no step is longer than these many days.
    let longest = match every {
        Every::Week => 7,
        Every::Month => 31,
        Every::Quarter => 92,
        Every::Year => 366,
    };
    let mut k = ((x - s) / longest).max(0);
    while day_number(&occurrence(start, every, k).unwrap_or_default()).unwrap_or(i64::MAX) < x {
        k += 1;
    }
    Ok(k)
}

fn org_today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

fn check_lines(conn: &Connection, entity: i64, lines: &[bills::Line]) -> CoreResult<()> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "a repeating bill has 1 to {MAX_LINES} lines"
        )));
    }
    for l in lines {
        if l.amount_cents <= 0 {
            return Err(CoreError::Invalid("each line needs an amount".into()));
        }
        let ok: Option<i64> = conn
            .query_row(
                "SELECT id FROM account WHERE id = ?1 AND legal_entity_id = ?2 AND status = 'active'",
                (l.account_id, entity),
                |r| r.get(0),
            )
            .optional()?;
        if ok.is_none() {
            return Err(CoreError::Invalid(
                "each line needs an active account of this company".into(),
            ));
        }
    }
    Ok(())
}

/// Sets up a repeating bill. Needs the right to enter bills in the company.
pub fn create(conn: &Connection, ctx: &Ctx, r: &RepeatInput) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, r.legal_entity_id)?;
    let start = valid_date(&r.start_on)?;
    let vendor: Option<(i64, bool)> = conn
        .query_row(
            "SELECT legal_entity_id, archived FROM vendor WHERE id = ?1",
            [r.vendor_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    match vendor {
        Some((e, false)) if e == r.legal_entity_id => {}
        _ => {
            return Err(CoreError::Invalid(
                "pick an active vendor of this company".into(),
            ))
        }
    }
    let unit_company: Option<i64> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1 AND status = 'active'",
            [r.unit_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    if unit_company != Some(r.legal_entity_id) {
        return Err(CoreError::Invalid(
            "pick a location or office of this company".into(),
        ));
    }
    check_lines(conn, r.legal_entity_id, &r.lines)?;
    let (end_on, end_after) = match &r.ends {
        Ends::Never => (None, None),
        Ends::After(n) if *n > 0 && *n <= 1_000 => (None, Some(*n)),
        Ends::After(_) => return Err(CoreError::Invalid("end after 1 to 1,000 bills".into())),
        Ends::On(d) if valid_date(d)? >= start => (Some(d.clone()), None),
        Ends::On(_) => {
            return Err(CoreError::Invalid(
                "the end date comes after the first bill".into(),
            ))
        }
    };
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM bill_repeat WHERE legal_entity_id = ?1 AND status IN ('active', 'paused')",
        [r.legal_entity_id],
        |x| x.get(0),
    )?;
    if count >= MAX_PER_COMPANY {
        return Err(CoreError::Invalid(format!(
            "a company has at most {MAX_PER_COMPANY} repeating bills; stop one first"
        )));
    }
    let memo = r.memo.as_deref().map(str::trim).filter(|m| !m.is_empty());
    if memo.is_some_and(|m| m.chars().count() > 500) {
        return Err(CoreError::Invalid("the memo is too long".into()));
    }
    conn.execute(
        "INSERT INTO bill_repeat (legal_entity_id, vendor_id, unit_id, memo, every, start_on,
             end_on, end_after, next_on, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?6, ?9, ?10)",
        rusqlite::params![
            r.legal_entity_id,
            r.vendor_id,
            r.unit_id,
            memo,
            r.every.key(),
            &r.start_on,
            end_on,
            end_after,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    for l in &r.lines {
        conn.execute(
            "INSERT INTO bill_repeat_line (repeat_id, account_id, amount_cents, memo) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, l.account_id, l.amount_cents, l.memo.as_deref()],
        )?;
    }
    event(conn, ctx, "bill.repeat_create", &load(conn, id)?)?;
    Ok(id)
}

fn event(conn: &Connection, ctx: &Ctx, action: &str, r: &Repeat) -> CoreResult<()> {
    let digest = format!(
        "{}|{}|{}|{}|{:?}|{:?}|{}|{:?}",
        r.vendor_id,
        r.unit_id,
        r.total_cents,
        r.every.key(),
        r.ends,
        r.next_on,
        r.state.key(),
        r.paused_reason
    );
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .node(r.unit_id)
            .record(&format!("bill_repeat:{}", r.id))
            .after(digest.as_bytes()),
    )
    .map(|_| ())
}

fn load(conn: &Connection, id: i64) -> CoreResult<Repeat> {
    let mut r = conn
        .query_row(
            "SELECT r.id, r.legal_entity_id, r.vendor_id, v.name, r.unit_id, r.memo, r.every,
                    r.start_on, r.end_on, r.end_after, r.made, r.next_on, r.status,
                    r.paused_reason, r.last_bill_id, r.created_by
             FROM bill_repeat r JOIN vendor v ON v.id = r.vendor_id WHERE r.id = ?1",
            [id],
            |x| {
                let end_on: Option<String> = x.get(8)?;
                let end_after: Option<i64> = x.get(9)?;
                Ok(Repeat {
                    id: x.get(0)?,
                    legal_entity_id: x.get(1)?,
                    vendor_id: x.get(2)?,
                    vendor_name: x.get(3)?,
                    unit_id: x.get(4)?,
                    memo: x.get(5)?,
                    lines: vec![],
                    total_cents: 0,
                    every: Every::from_key(&x.get::<_, String>(6)?),
                    start_on: x.get(7)?,
                    ends: match (end_on, end_after) {
                        (Some(d), _) => Ends::On(d),
                        (_, Some(n)) => Ends::After(n),
                        _ => Ends::Never,
                    },
                    made: x.get(10)?,
                    next_on: x.get(11)?,
                    state: State::from_key(&x.get::<_, String>(12)?),
                    paused_reason: x.get(13)?,
                    last_bill_id: x.get(14)?,
                    created_by: x.get(15)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("repeating bill {id}")))?;
    r.lines = conn
        .prepare_cached(
            "SELECT account_id, amount_cents, memo FROM bill_repeat_line WHERE repeat_id = ?1 ORDER BY rowid",
        )?
        .query_map([id], |x| {
            Ok(bills::Line {
                account_id: x.get(0)?,
                amount_cents: x.get(1)?,
                memo: x.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    r.total_cents = r.lines.iter().map(|l| l.amount_cents).sum();
    Ok(r)
}

/// A company's repeating bills, stopped and ended ones last.
pub fn list(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Repeat>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM bill_repeat WHERE legal_entity_id = ?1
             ORDER BY status IN ('stopped', 'ended'), next_on, id LIMIT 500",
        )?
        .query_map([entity], |x| x.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| load(conn, id)).collect()
}

/// Pauses, resumes or stops a schedule. Resuming starts at the next date on
/// or after today: missed dates aren't entered.
pub fn set_state(conn: &Connection, ctx: &Ctx, id: i64, action: Action) -> CoreResult<()> {
    let r = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, r.legal_entity_id)?;
    let (state, next, audit_action) = match (action, r.state) {
        (Action::Pause, State::Active) => (State::Paused, r.next_on.clone(), "bill.repeat_pause"),
        (Action::Resume, State::Paused) => {
            let today = org_today(conn, ctx.now_ns)?;
            let k = first_index_on_or_after(&r.start_on, r.every, &today)?;
            let next = occurrence(&r.start_on, r.every, k);
            (State::Active, next, "bill.repeat_resume")
        }
        (Action::Stop, State::Active | State::Paused) => (State::Stopped, None, "bill.repeat_stop"),
        _ => {
            return Err(CoreError::Invalid(format!(
                "this repeating bill is {}",
                r.state.key()
            )))
        }
    };
    conn.execute(
        "UPDATE bill_repeat SET status = ?2, next_on = ?3, paused_reason = NULL WHERE id = ?1",
        rusqlite::params![id, state.key(), next],
    )?;
    let after = load(conn, id)?;
    // Resuming past an end date ends it at once.
    if state == State::Active && finished(&after) {
        end(conn, id)?;
    }
    event(conn, ctx, audit_action, &load(conn, id)?)
}

fn finished(r: &Repeat) -> bool {
    match (&r.ends, &r.next_on) {
        (_, None) => true,
        (Ends::On(d), Some(n)) => n > d,
        (Ends::After(k), _) => r.made >= *k,
        (Ends::Never, _) => false,
    }
}

fn end(conn: &Connection, id: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE bill_repeat SET status = 'ended', next_on = NULL WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// The first day of the first open month on or after `date`, if that month
/// is closed for bills; None when `date` can be used.
fn open_date(
    conn: &Connection,
    entity: i64,
    date: &str,
    now_ns: u64,
) -> CoreResult<Option<String>> {
    let mut p: u32 =
        date[0..4].parse::<u32>().unwrap_or(0) * 100 + date[5..7].parse::<u32>().unwrap_or(1);
    if period::status_at(conn, entity, p, now_ns)? == period::Status::Open {
        return Ok(None);
    }
    for _ in 0..36 {
        p = if p % 100 == 12 {
            (p / 100 + 1) * 100 + 1
        } else {
            p + 1
        };
        if period::status_at(conn, entity, p, now_ns)? == period::Status::Open {
            return Ok(Some(format!("{}-{:02}-01", p / 100, p % 100)));
        }
    }
    Err(CoreError::Invalid(
        "no open month in the next three years".into(),
    ))
}

fn pause_for(conn: &Connection, ctx: &Ctx, r: &Repeat, reason: &str) -> CoreResult<()> {
    conn.execute(
        "UPDATE bill_repeat SET status = 'paused', paused_reason = ?2 WHERE id = ?1",
        rusqlite::params![r.id, reason],
    )?;
    tasks::assign(
        conn,
        ctx,
        &r.created_by,
        &format!("Repeating bill from {} paused: {reason}", r.vendor_name),
        &format!("bill_repeat:{}", r.id),
        Some(r.unit_id),
        None,
    )?;
    event(conn, ctx, "bill.repeat_pause", &load(conn, r.id)?)
}

/// Enters every bill that is due, as the person who set each schedule up.
/// Called hourly. Returns how many bills were entered.
pub fn run_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let system = Ctx::system(now_ns);
    let today = org_today(conn, now_ns)?;
    let due: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM bill_repeat WHERE status = 'active' AND next_on <= ?1 ORDER BY next_on, id LIMIT 200",
        )?
        .query_map([&today], |x| x.get(0))?
        .collect::<Result<_, _>>()?;
    let mut made = 0;
    for id in due {
        let r = load(conn, id)?;
        if finished(&r) {
            end(conn, id)?;
            event(conn, &system, "bill.repeat_end", &load(conn, id)?)?;
            continue;
        }
        // After downtime, enter only the latest missed date.
        let k_today = first_index_on_or_after(&r.start_on, r.every, &today)?;
        let today_is_date =
            occurrence(&r.start_on, r.every, k_today).as_deref() == Some(today.as_str());
        let mut k = if today_is_date {
            k_today
        } else {
            (k_today - 1).max(0)
        };
        // Never past the end date: the last date on or before it.
        if let Ends::On(last) = &r.ends {
            let after_last = localtime::add_days(last, 1).unwrap_or_default();
            k = k.min(first_index_on_or_after(&r.start_on, r.every, &after_last)? - 1);
        }
        let date = occurrence(&r.start_on, r.every, k).unwrap_or_else(|| today.clone());
        let next = occurrence(&r.start_on, r.every, k + 1);
        // Archived vendor or account: pause with a task, nothing entered.
        let vendor_archived: bool = conn.query_row(
            "SELECT archived FROM vendor WHERE id = ?1",
            [r.vendor_id],
            |x| x.get(0),
        )?;
        if vendor_archived {
            pause_for(conn, &system, &r, "the vendor is archived")?;
            continue;
        }
        if check_lines(conn, r.legal_entity_id, &r.lines).is_err() {
            pause_for(conn, &system, &r, "an account on it is archived")?;
            continue;
        }
        let as_owner = Ctx {
            actor: r.created_by.clone(),
            now_ns,
        };
        let moved = open_date(conn, r.legal_entity_id, &date, now_ns)?;
        let bill_date = moved.clone().unwrap_or_else(|| date.clone());
        let mut memo = r.memo.clone().unwrap_or_default();
        if moved.is_some() {
            if !memo.is_empty() {
                memo.push_str(". ");
            }
            memo.push_str(&format!(
                "Due {date}; dated {bill_date} because {} is closed",
                &date[0..7]
            ));
        }
        let input = bills::BillInput {
            legal_entity_id: r.legal_entity_id,
            vendor_id: r.vendor_id,
            kind: bills::Kind::Bill,
            vendor_ref: None,
            bill_date: bill_date.clone(),
            due_date: None,
            unit_id: r.unit_id,
            memo: (!memo.is_empty()).then_some(memo),
            file_id: None,
            lines: r.lines.clone(),
        };
        // A rights change since setup pauses the schedule instead of failing the run.
        let bill = match bills::create(conn, &as_owner, &input) {
            Ok(b) => b,
            Err(CoreError::Denied(_)) => {
                pause_for(
                    conn,
                    &system,
                    &r,
                    "whoever set it up can no longer enter bills",
                )?;
                continue;
            }
            Err(e) => return Err(e),
        };
        bills::submit(conn, &as_owner, bill.id)?;
        conn.execute(
            "UPDATE bill_repeat SET made = made + 1, next_on = ?2, last_bill_id = ?3 WHERE id = ?1",
            rusqlite::params![id, next, bill.id],
        )?;
        tasks::assign(
            conn,
            &system,
            &r.created_by,
            &format!(
                "Repeating bill from {} for {} was entered: check the amount before it's approved",
                r.vendor_name,
                crate::invoices::money(r.total_cents)
            ),
            &format!("bill:{}", bill.id),
            Some(r.unit_id),
            Some(&bill_date),
        )?;
        let after = load(conn, id)?;
        event(conn, &system, "bill.repeat_enter", &after)?;
        if finished(&after) {
            end(conn, id)?;
        }
        made += 1;
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bills::{Line, Vendor};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER, STAFF};

    fn at(date: &str) -> u64 {
        localtime::local_noon_ns(date, "America/Chicago").unwrap()
    }

    fn vendor(s: &Sample) -> i64 {
        if let Ok(v) = s.conn.query_row(
            "SELECT id FROM vendor WHERE name = 'Lakeview Properties'",
            [],
            |r| r.get(0),
        ) {
            return v;
        }
        bills::save_vendor(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Vendor {
                id: None,
                legal_entity_id: s.company_a,
                name: "Lakeview Properties".into(),
                email: None,
                terms_days: 10,
                archived: false,
            },
        )
        .unwrap()
    }

    fn rent(s: &Sample, every: Every, start: &str, ends: Ends) -> i64 {
        let account = ledger_id(s, "6100");
        create(
            &s.conn,
            &ctx(ACCOUNTANT),
            &RepeatInput {
                legal_entity_id: s.company_a,
                vendor_id: vendor(s),
                unit_id: s.location_1,
                memo: Some("Rent".into()),
                lines: vec![Line {
                    account_id: account,
                    amount_cents: 640_000,
                    memo: None,
                }],
                every,
                start_on: start.into(),
                ends,
            },
        )
        .unwrap()
    }

    fn ledger_id(s: &Sample, code: &str) -> i64 {
        crate::ledger::account_id_by_code(&s.conn, s.company_a, code).unwrap()
    }

    fn get(s: &Sample, id: i64) -> Repeat {
        load(&s.conn, id).unwrap()
    }

    #[test]
    fn dates_fall_on_the_last_day_of_shorter_months() {
        let d: Vec<_> = (0..4)
            .map(|k| occurrence("2026-01-31", Every::Month, k).unwrap())
            .collect();
        assert_eq!(d, ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30"]);
        assert_eq!(
            occurrence("2024-02-29", Every::Year, 1).unwrap(),
            "2025-02-28"
        );
        assert_eq!(
            occurrence("2026-11-30", Every::Quarter, 1).unwrap(),
            "2027-02-28"
        );
        assert_eq!(
            occurrence("2026-12-21", Every::Week, 2).unwrap(),
            "2027-01-04"
        );
        assert_eq!(
            first_index_on_or_after("2026-01-31", Every::Month, "2026-03-01").unwrap(),
            2
        );
        assert_eq!(
            first_index_on_or_after("2026-01-01", Every::Month, "2025-06-01").unwrap(),
            0
        );
    }

    #[test]
    fn rent_is_entered_on_the_first_and_waits_for_approval_with_a_task() {
        let s = sample();
        let id = rent(&s, Every::Month, "2027-01-01", Ends::Never);
        assert_eq!(run_due(&s.conn, at("2026-12-31")).unwrap(), 0);
        assert_eq!(run_due(&s.conn, at("2027-01-01")).unwrap(), 1);
        // The next hour enters nothing more.
        assert_eq!(
            run_due(&s.conn, at("2027-01-01") + 3_600_000_000_000).unwrap(),
            0
        );
        let r = get(&s, id);
        assert_eq!((r.made, r.next_on.as_deref()), (1, Some("2027-02-01")));
        let b = bills::get(&s.conn, &ctx(ACCOUNTANT), r.last_bill_id.unwrap()).unwrap();
        assert_eq!(
            (
                b.status,
                b.bill_date.as_str(),
                b.total_cents,
                b.created_by.as_str(),
                b.due_date.as_str()
            ),
            (
                bills::Status::Submitted,
                "2027-01-01",
                640_000,
                ACCOUNTANT,
                "2027-01-11"
            )
        );
        let tasks = tasks::inbox(&s.conn, &ctx(ACCOUNTANT)).unwrap();
        assert!(tasks
            .iter()
            .any(|t| t.record.as_deref() == Some(&*format!("bill:{}", b.id))
                && t.title
                    .starts_with("Repeating bill from Lakeview Properties")));
    }

    #[test]
    fn paused_schedules_skip_dates_and_resume_without_backfill() {
        let s = sample();
        let id = rent(&s, Every::Month, "2027-01-01", Ends::Never);
        set_state(&s.conn, &ctx(ACCOUNTANT), id, Action::Pause).unwrap();
        assert_eq!(run_due(&s.conn, at("2027-03-05")).unwrap(), 0);
        let resume = Ctx {
            now_ns: at("2027-03-05"),
            ..ctx(ACCOUNTANT)
        };
        set_state(&s.conn, &resume, id, Action::Resume).unwrap();
        assert_eq!(get(&s, id).next_on.as_deref(), Some("2027-04-01"));
        assert_eq!(run_due(&s.conn, at("2027-03-06")).unwrap(), 0);
        set_state(&s.conn, &ctx(ACCOUNTANT), id, Action::Stop).unwrap();
        assert_eq!(get(&s, id).state, State::Stopped);
        assert!(set_state(&s.conn, &ctx(ACCOUNTANT), id, Action::Resume).is_err());
    }

    #[test]
    fn it_ends_on_its_date_or_count_and_catches_up_one_date_only() {
        let s = sample();
        let dated = rent(&s, Every::Week, "2027-01-04", Ends::On("2027-01-12".into()));
        let counted = rent(&s, Every::Month, "2027-01-01", Ends::After(1));
        // Down for three weeks: one bill each, for the latest missed date.
        assert_eq!(run_due(&s.conn, at("2027-01-20")).unwrap(), 2);
        let d = get(&s, dated);
        let b = bills::get(&s.conn, &ctx(ACCOUNTANT), d.last_bill_id.unwrap()).unwrap();
        assert_eq!(b.bill_date, "2027-01-11", "the end date caps the catch-up");
        assert_eq!((d.made, d.state), (1, State::Ended));
        assert_eq!(get(&s, counted).state, State::Ended);
        assert_eq!(run_due(&s.conn, at("2027-02-02")).unwrap(), 0);
    }

    #[test]
    fn a_closed_month_moves_the_date_and_says_so() {
        let s = sample();
        let id = rent(&s, Every::Month, "2026-12-31", Ends::Never);
        s.conn
            .execute(
                "INSERT INTO period_close (legal_entity_id, period, status, soft_closed_by, soft_closed_at_ns, changed_at_ns)
                 VALUES (?1, 202612, 'soft_closed', 'x', 1, 1)",
                [s.company_a],
            )
            .unwrap();
        assert_eq!(run_due(&s.conn, at("2027-01-02")).unwrap(), 1);
        let b = bills::get(&s.conn, &ctx(ACCOUNTANT), get(&s, id).last_bill_id.unwrap()).unwrap();
        assert_eq!(b.bill_date, "2027-01-01");
        assert_eq!(
            b.memo.as_deref(),
            Some("Rent. Due 2026-12-31; dated 2027-01-01 because 2026-12 is closed")
        );
        assert_eq!(get(&s, id).next_on.as_deref(), Some("2027-01-31"));
    }

    #[test]
    fn an_archived_vendor_pauses_it_with_a_task() {
        let s = sample();
        let id = rent(&s, Every::Month, "2027-01-01", Ends::Never);
        s.conn
            .execute("UPDATE vendor SET archived = 1", [])
            .unwrap();
        assert_eq!(run_due(&s.conn, at("2027-01-01")).unwrap(), 0);
        let r = get(&s, id);
        assert_eq!(
            (r.state, r.paused_reason.as_deref()),
            (State::Paused, Some("the vendor is archived"))
        );
        assert!(tasks::inbox(&s.conn, &ctx(ACCOUNTANT))
            .unwrap()
            .iter()
            .any(|t| t.record.as_deref() == Some(&*format!("bill_repeat:{id}"))));
    }

    #[test]
    fn only_people_who_enter_bills_set_one_up() {
        let s = sample();
        let id = rent(&s, Every::Month, "2027-01-01", Ends::Never);
        for who in [MANAGER, STAFF] {
            assert!(
                matches!(
                    set_state(&s.conn, &ctx(who), id, Action::Stop),
                    Err(CoreError::Denied(_))
                ),
                "{who}"
            );
        }
        let mut bad = RepeatInput {
            legal_entity_id: s.company_a,
            vendor_id: get(&s, id).vendor_id,
            unit_id: s.location_3,
            memo: None,
            lines: vec![Line {
                account_id: ledger_id(&s, "6100"),
                amount_cents: 1,
                memo: None,
            }],
            every: Every::Month,
            start_on: "2027-01-01".into(),
            ends: Ends::Never,
        };
        assert!(
            create(&s.conn, &ctx(ACCOUNTANT), &bad).is_err(),
            "another company's place"
        );
        bad.unit_id = s.location_1;
        bad.ends = Ends::On("2026-12-01".into());
        assert!(
            create(&s.conn, &ctx(ACCOUNTANT), &bad).is_err(),
            "ends before it starts"
        );
    }
}
