//! Retainer invoices (#301; board 29, decision 0036).
//!
//! A retainer (or mixed) client gets a monthly amount, a line description and a
//! day of the month. On that day the hourly timer ([`run_due`]) prepares a
//! draft invoice as whoever set the retainer up and gives them a task to review
//! and send it. Nothing is sent without a person.
//!
//! - The draft is for the month of the next 1st on or after the day it is
//!   prepared: prepared on the 1st, it is for that month; on the 25th, for the
//!   next one. One draft per client and month.
//! - A 29th to 31st falls on the last day of shorter months. After downtime at
//!   most one missed month is prepared.
//! - Paused retainers prepare nothing; resuming starts at the next date.
//! - A client that is archived or no longer billed by retainer stops it.
//! - Hourly time for a mixed client stays on the "from approved time" flow.

use rusqlite::{Connection, OptionalExtension};

use crate::access::{self, cap};
use crate::invoices::{self, BillingMethod};
use crate::localtime::{civil_from_days, day_number, days_from_civil};
use crate::{audit, localtime, tasks, CoreError, CoreResult, Ctx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Paused,
    Stopped,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            State::Active => "active",
            State::Paused => "paused",
            State::Stopped => "stopped",
        }
    }
    fn from_key(k: &str) -> State {
        match k {
            "paused" => State::Paused,
            "stopped" => State::Stopped,
            _ => State::Active,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetainerInput {
    pub amount_cents: i64,
    pub description: String,
    /// Day of the month it is prepared, 1 to 31.
    pub day: u32,
}

/// One month's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// YYYY-MM the invoice is for.
    pub month: String,
    pub invoice_id: i64,
    pub total_cents: i64,
    pub status: invoices::Status,
    /// Local date it was prepared.
    pub prepared_on: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retainer {
    pub client_id: i64,
    pub amount_cents: i64,
    pub description: String,
    pub day: u32,
    pub next_on: Option<String>,
    pub state: State,
    pub stopped_reason: Option<String>,
    pub created_by: String,
    /// The last 12 months' drafts, newest first.
    pub prepared: Vec<Prepared>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Resume,
}

fn ymd(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_in_month(y: i64, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

/// The date `day` falls on in month `y`-`m`, clamped to the month's last day.
fn date_in(y: i64, m: u32, day: u32) -> String {
    ymd(days_from_civil(y, m, day.min(days_in_month(y, m))))
}

fn ym(date: &str) -> (i64, u32) {
    (
        date[0..4].parse().unwrap_or(2000),
        date[5..7].parse().unwrap_or(1),
    )
}

fn next_month(y: i64, m: u32) -> (i64, u32) {
    if m == 12 {
        (y + 1, 1)
    } else {
        (y, m + 1)
    }
}

fn prev_month(y: i64, m: u32) -> (i64, u32) {
    if m == 1 {
        (y - 1, 12)
    } else {
        (y, m - 1)
    }
}

/// The first preparation date on or after `on`.
pub fn next_date(day: u32, on: &str) -> String {
    let (y, m) = ym(on);
    let this = date_in(y, m, day);
    if this.as_str() >= on {
        this
    } else {
        let (ny, nm) = next_month(y, m);
        date_in(ny, nm, day)
    }
}

/// The month (YYYY-MM) a draft prepared on `date` is for: that of the next
/// 1st on or after it.
pub fn month_for(date: &str) -> String {
    let (y, m) = ym(date);
    if date.ends_with("-01") {
        format!("{y:04}-{m:02}")
    } else {
        let (ny, nm) = next_month(y, m);
        format!("{ny:04}-{nm:02}")
    }
}

fn month_name(month: &str) -> String {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (y, m) = (&month[0..4], month[5..7].parse::<usize>().unwrap_or(1));
    format!("{} {y}", NAMES[(m - 1).min(11)])
}

fn org_today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

fn by_retainer(m: BillingMethod) -> bool {
    matches!(m, BillingMethod::Retainer | BillingMethod::Mix)
}

/// Sets (or changes) a client's retainer. The client must be billed by
/// retainer or a mix. The first draft is prepared on the next `day`.
pub fn set(conn: &Connection, ctx: &Ctx, client_id: i64, r: &RetainerInput) -> CoreResult<()> {
    let client = invoices::load_client(conn, client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    if client.archived || !by_retainer(client.billing_method) {
        return Err(CoreError::Invalid(
            "only an active client billed by retainer or a mix has a retainer".into(),
        ));
    }
    if r.amount_cents <= 0 || r.amount_cents > crate::ledger::MAX_LINE_CENTS {
        return Err(CoreError::Invalid("enter the monthly amount".into()));
    }
    if !(1..=31).contains(&r.day) {
        return Err(CoreError::Invalid("the day is 1 to 31".into()));
    }
    let description = r.description.trim();
    if description.is_empty() || description.chars().count() > 300 {
        return Err(CoreError::Invalid(
            "a line description of up to 300 characters".into(),
        ));
    }
    let next = next_date(r.day, &org_today(conn, ctx.now_ns)?);
    conn.execute(
        "INSERT INTO client_retainer (client_id, amount_cents, description, day, next_on, status,
             created_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7)
         ON CONFLICT (client_id) DO UPDATE SET amount_cents = excluded.amount_cents,
             description = excluded.description, day = excluded.day,
             next_on = CASE WHEN status = 'active' THEN excluded.next_on ELSE next_on END,
             status = CASE WHEN status = 'stopped' THEN 'active' ELSE status END,
             stopped_reason = NULL, created_by = excluded.created_by,
             updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![
            client_id,
            r.amount_cents,
            description,
            r.day,
            next,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    // A stopped retainer set again starts at the next date.
    conn.execute(
        "UPDATE client_retainer SET next_on = ?2 WHERE client_id = ?1 AND status = 'active'",
        rusqlite::params![client_id, next],
    )?;
    event(
        conn,
        ctx,
        "invoice.retainer_set",
        client.legal_entity_id,
        client_id,
    )
}

fn event(conn: &Connection, ctx: &Ctx, action: &str, entity: i64, client: i64) -> CoreResult<()> {
    let r = load(conn, client)?;
    let digest = format!(
        "{}|{}|{}|{:?}|{}",
        r.amount_cents,
        r.day,
        r.description,
        r.next_on,
        r.state.key()
    );
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .node(entity)
            .record(&format!("client:{client}"))
            .after(digest.as_bytes()),
    )
    .map(|_| ())
}

fn load_opt(conn: &Connection, client_id: i64) -> CoreResult<Option<Retainer>> {
    let Some(mut r) = conn
        .query_row(
            "SELECT client_id, amount_cents, description, day, next_on, status, stopped_reason,
                    created_by
             FROM client_retainer WHERE client_id = ?1",
            [client_id],
            |x| {
                Ok(Retainer {
                    client_id: x.get(0)?,
                    amount_cents: x.get(1)?,
                    description: x.get(2)?,
                    day: x.get(3)?,
                    next_on: x.get(4)?,
                    state: State::from_key(&x.get::<_, String>(5)?),
                    stopped_reason: x.get(6)?,
                    created_by: x.get(7)?,
                    prepared: vec![],
                })
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let tz = crate::home::org_time_zone(conn)?;
    r.prepared = conn
        .prepare_cached(
            "SELECT ri.month, i.id, i.total_cents, i.status, i.created_at_ns
             FROM retainer_invoice ri JOIN invoice i ON i.id = ri.invoice_id
             WHERE ri.client_id = ?1 ORDER BY ri.month DESC LIMIT 12",
        )?
        .query_map([client_id], |x| {
            Ok(Prepared {
                month: x.get(0)?,
                invoice_id: x.get(1)?,
                total_cents: x.get(2)?,
                status: invoice_status(&x.get::<_, String>(3)?),
                prepared_on: localtime::local_date(x.get::<_, i64>(4)? as u64, &tz),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some(r))
}

fn invoice_status(k: &str) -> invoices::Status {
    match k {
        "sent" => invoices::Status::Sent,
        "paid" => invoices::Status::Paid,
        "void" => invoices::Status::Void,
        _ => invoices::Status::Draft,
    }
}

fn load(conn: &Connection, client_id: i64) -> CoreResult<Retainer> {
    load_opt(conn, client_id)?
        .ok_or_else(|| CoreError::NotFound(format!("retainer for client {client_id}")))
}

/// A client's retainer, if it has one.
pub fn get(conn: &Connection, ctx: &Ctx, client_id: i64) -> CoreResult<Option<Retainer>> {
    let client = invoices::load_client(conn, client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_READ, client.legal_entity_id)?;
    load_opt(conn, client_id)
}

/// Pauses or resumes. Resuming starts at the next date on or after today.
pub fn set_state(conn: &Connection, ctx: &Ctx, client_id: i64, action: Action) -> CoreResult<()> {
    let client = invoices::load_client(conn, client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    let r = load(conn, client_id)?;
    match (action, r.state) {
        (Action::Pause, State::Active) => {
            conn.execute(
                "UPDATE client_retainer SET status = 'paused', updated_at_ns = ?2 WHERE client_id = ?1",
                rusqlite::params![client_id, ctx.now_ns as i64],
            )?;
            event(
                conn,
                ctx,
                "invoice.retainer_pause",
                client.legal_entity_id,
                client_id,
            )
        }
        (Action::Resume, State::Paused) => {
            let next = next_date(r.day, &org_today(conn, ctx.now_ns)?);
            conn.execute(
                "UPDATE client_retainer SET status = 'active', next_on = ?2, updated_at_ns = ?3
                 WHERE client_id = ?1",
                rusqlite::params![client_id, next, ctx.now_ns as i64],
            )?;
            event(
                conn,
                ctx,
                "invoice.retainer_resume",
                client.legal_entity_id,
                client_id,
            )
        }
        _ => Err(CoreError::Invalid(format!(
            "this retainer is {}",
            r.state.key()
        ))),
    }
}

fn stop(conn: &Connection, ctx: &Ctx, entity: i64, client_id: i64, reason: &str) -> CoreResult<()> {
    conn.execute(
        "UPDATE client_retainer SET status = 'stopped', next_on = NULL, stopped_reason = ?2,
             updated_at_ns = ?3 WHERE client_id = ?1",
        rusqlite::params![client_id, reason, ctx.now_ns as i64],
    )?;
    event(conn, ctx, "invoice.retainer_stop", entity, client_id)
}

/// Prepares every retainer draft that is due. Called hourly. Returns how many
/// drafts were made.
pub fn run_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let system = Ctx::system(now_ns);
    let today = org_today(conn, now_ns)?;
    let due: Vec<i64> = conn
        .prepare_cached(
            "SELECT client_id FROM client_retainer WHERE status = 'active' AND next_on <= ?1
             ORDER BY next_on, client_id LIMIT 200",
        )?
        .query_map([&today], |x| x.get(0))?
        .collect::<Result<_, _>>()?;
    let mut made = 0;
    for client_id in due {
        let r = load(conn, client_id)?;
        let client = invoices::load_client(conn, client_id)?;
        if client.archived {
            stop(
                conn,
                &system,
                client.legal_entity_id,
                client_id,
                "the client is archived",
            )?;
            continue;
        }
        if !by_retainer(client.billing_method) {
            stop(
                conn,
                &system,
                client.legal_entity_id,
                client_id,
                "the client is no longer billed by retainer",
            )?;
            continue;
        }
        // After downtime, only the latest missed date.
        let (y, m) = ym(&today);
        let this = date_in(y, m, r.day);
        let date = if this <= today {
            this
        } else {
            let (py, pm) = prev_month(y, m);
            date_in(py, pm, r.day)
        };
        let month = month_for(&date);
        let next = {
            let (dy, dm) = ym(&date);
            let (ny, nm) = next_month(dy, dm);
            date_in(ny, nm, r.day)
        };
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM retainer_invoice WHERE client_id = ?1 AND month = ?2)",
            rusqlite::params![client_id, &month],
            |x| x.get(0),
        )?;
        if !exists {
            let as_setter = Ctx {
                actor: r.created_by.clone(),
                now_ns,
            };
            let draft = invoices::Draft {
                client_id,
                memo: format!("Retainer for {}", month_name(&month)),
                lines: vec![invoices::Line {
                    description: r.description.clone(),
                    quantity_milli: 1000,
                    unit_price_cents: r.amount_cents,
                    account_id: None,
                }],
            };
            let invoice = match invoices::create_invoice(conn, &as_setter, &draft) {
                Ok(id) => id,
                Err(CoreError::Denied(_)) => {
                    stop(
                        conn,
                        &system,
                        client.legal_entity_id,
                        client_id,
                        "whoever set it up can no longer prepare invoices",
                    )?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            conn.execute(
                "INSERT INTO retainer_invoice (client_id, month, invoice_id) VALUES (?1, ?2, ?3)",
                rusqlite::params![client_id, &month, invoice],
            )?;
            tasks::assign(
                conn,
                &system,
                &r.created_by,
                &format!(
                    "Retainer invoice for {} ({}) is ready: review and send it",
                    client.name,
                    month_name(&month)
                ),
                &format!("invoice:{invoice}"),
                Some(client.unit_id),
                Some(&date),
            )?;
            audit::record(
                conn,
                &system,
                &audit::Event::ok("invoice.retainer_created")
                    .node(client.legal_entity_id)
                    .record(&format!("invoice:{invoice}"))
                    .after(format!("{client_id}|{month}|{}", r.amount_cents).as_bytes()),
            )?;
            made += 1;
        }
        conn.execute(
            "UPDATE client_retainer SET next_on = ?2 WHERE client_id = ?1",
            rusqlite::params![client_id, next],
        )?;
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER};
    use crate::invoices::{Client, Delivery};

    fn at(date: &str) -> u64 {
        localtime::local_noon_ns(date, "America/Chicago").unwrap()
    }

    fn client(s: &Sample, method: BillingMethod) -> Client {
        let mut c = Client {
            id: 0,
            legal_entity_id: s.company_a,
            name: "Northwind Dental".into(),
            email: String::new(),
            billing_method: method,
            hourly_rate_cents: 9_500,
            terms_days: 15,
            delivery: Delivery::Link,
            unit_id: s.location_1,
            business_line_id: None,
            archived: false,
        };
        c.id = invoices::save_client(&s.conn, &ctx(ACCOUNTANT), &c).unwrap();
        c
    }

    fn retainer(s: &Sample, c: &Client, day: u32, on: &str) {
        set(
            &s.conn,
            &Ctx {
                now_ns: at(on),
                ..ctx(ACCOUNTANT)
            },
            c.id,
            &RetainerInput {
                amount_cents: 200_000,
                description: "Monthly bookkeeping retainer".into(),
                day,
            },
        )
        .unwrap();
    }

    #[test]
    fn dates_and_months() {
        assert_eq!(next_date(31, "2026-11-05"), "2026-11-30");
        assert_eq!(next_date(1, "2026-12-14"), "2027-01-01");
        assert_eq!(next_date(14, "2026-12-14"), "2026-12-14");
        assert_eq!(month_for("2027-01-01"), "2027-01");
        assert_eq!(month_for("2026-12-25"), "2027-01");
        assert_eq!(month_name("2027-01"), "January 2027");
    }

    #[test]
    fn a_draft_is_prepared_on_the_first_with_a_task_and_only_once() {
        let s = sample();
        let c = client(&s, BillingMethod::Retainer);
        retainer(&s, &c, 1, "2026-12-14");
        assert_eq!(run_due(&s.conn, at("2026-12-31")).unwrap(), 0);
        assert_eq!(run_due(&s.conn, at("2027-01-01")).unwrap(), 1);
        assert_eq!(
            run_due(&s.conn, at("2027-01-01") + 3_600_000_000_000).unwrap(),
            0
        );
        let r = get(&s.conn, &ctx(ACCOUNTANT), c.id).unwrap().unwrap();
        assert_eq!(r.next_on.as_deref(), Some("2027-02-01"));
        let p = &r.prepared[0];
        assert_eq!(
            (p.month.as_str(), p.total_cents, p.status),
            ("2027-01", 200_000, invoices::Status::Draft)
        );
        let inv = invoices::get_invoice(&s.conn, &ctx(ACCOUNTANT), p.invoice_id).unwrap();
        assert_eq!(inv.memo, "Retainer for January 2027");
        assert!(tasks::inbox(&s.conn, &ctx(ACCOUNTANT))
            .unwrap()
            .iter()
            .any(|t| t.record.as_deref() == Some(&*format!("invoice:{}", p.invoice_id))));
    }

    #[test]
    fn short_months_use_the_last_day_and_downtime_catches_up_once() {
        let s = sample();
        let c = client(&s, BillingMethod::Mix);
        retainer(&s, &c, 31, "2026-11-05");
        assert_eq!(
            get(&s.conn, &ctx(ACCOUNTANT), c.id)
                .unwrap()
                .unwrap()
                .next_on
                .as_deref(),
            Some("2026-11-30")
        );
        // Down from November to mid-January: one draft, for the December 31 date.
        assert_eq!(run_due(&s.conn, at("2027-01-15")).unwrap(), 1);
        let r = get(&s.conn, &ctx(ACCOUNTANT), c.id).unwrap().unwrap();
        assert_eq!(
            (r.prepared.len(), r.prepared[0].month.as_str()),
            (1, "2027-01")
        );
        assert_eq!(r.next_on.as_deref(), Some("2027-01-31"));
    }

    #[test]
    fn paused_and_hourly_clients_get_nothing() {
        let s = sample();
        let mut c = client(&s, BillingMethod::Retainer);
        retainer(&s, &c, 1, "2026-12-14");
        set_state(&s.conn, &ctx(ACCOUNTANT), c.id, Action::Pause).unwrap();
        assert_eq!(run_due(&s.conn, at("2027-01-01")).unwrap(), 0);
        set_state(
            &s.conn,
            &Ctx {
                now_ns: at("2027-01-05"),
                ..ctx(ACCOUNTANT)
            },
            c.id,
            Action::Resume,
        )
        .unwrap();
        assert_eq!(
            get(&s.conn, &ctx(ACCOUNTANT), c.id)
                .unwrap()
                .unwrap()
                .next_on
                .as_deref(),
            Some("2027-02-01")
        );
        c.billing_method = BillingMethod::Hourly;
        invoices::save_client(&s.conn, &ctx(ACCOUNTANT), &c).unwrap();
        assert_eq!(run_due(&s.conn, at("2027-02-01")).unwrap(), 0);
        let r = get(&s.conn, &ctx(ACCOUNTANT), c.id).unwrap().unwrap();
        assert_eq!(
            (r.state, r.stopped_reason.as_deref()),
            (
                State::Stopped,
                Some("the client is no longer billed by retainer")
            )
        );
    }

    #[test]
    fn only_retainer_clients_and_the_books_team() {
        let s = sample();
        let hourly = client(&s, BillingMethod::Hourly);
        let input = RetainerInput {
            amount_cents: 1,
            description: "x".into(),
            day: 1,
        };
        assert!(set(&s.conn, &ctx(ACCOUNTANT), hourly.id, &input).is_err());
        let s2 = sample();
        let c = client(&s2, BillingMethod::Retainer);
        assert!(matches!(
            set(&s2.conn, &ctx(MANAGER), c.id, &input),
            Err(CoreError::Denied(_))
        ));
        assert!(set(
            &s2.conn,
            &ctx(ACCOUNTANT),
            c.id,
            &RetainerInput { day: 32, ..input }
        )
        .is_err());
    }
}
