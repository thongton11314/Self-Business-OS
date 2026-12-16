//! The Monday digest email (#103; design doc "Weekly digest", mockup board 6).
//!
//! Every week at the scheduled local time (Monday 7 AM unless an admin changes
//! it) the owner and each location manager with a work email get one email:
//! cash now and the change on the week, revenue and expenses by location this
//! month, the top three alerts, approvals waiting, and what is due this week.
//! Each person's digest is their own Home, so a manager sees only their
//! location. The hourly timer checks each recipient's local time (their place's
//! time zone, so daylight saving is followed) and sends once per local date.

use crate::access::{self, cap, Role};
use crate::home::{self, DueKind};
use crate::mail_text;
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Recipients checked per run.
const MAX_RECIPIENTS: i64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// 0 is Monday, 6 is Sunday.
    pub weekday: u8,
    /// Local hour, 0 to 23.
    pub hour: u8,
    /// The app's address, for links in the email; set when an admin saves.
    pub app_origin: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            weekday: 0,
            hour: 7,
            app_origin: None,
        }
    }
}

pub fn settings(conn: &Connection) -> CoreResult<Settings> {
    Ok(conn
        .query_row(
            "SELECT enabled, weekday, hour, app_origin FROM digest_setting WHERE id = 1",
            [],
            |r| {
                Ok(Settings {
                    enabled: r.get(0)?,
                    weekday: r.get(1)?,
                    hour: r.get(2)?,
                    app_origin: r.get(3)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn org_root(conn: &Connection) -> CoreResult<i64> {
    conn.query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("organization".into()))
}

/// The schedule, for admins.
pub fn get(conn: &Connection, ctx: &Ctx) -> CoreResult<Settings> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, org_root(conn)?)?;
    settings(conn)
}

/// Sets the schedule (admins). `app_origin` is the address the admin is using,
/// so links in the email open the same app.
pub fn set(
    conn: &Connection,
    ctx: &Ctx,
    enabled: bool,
    weekday: u8,
    hour: u8,
    app_origin: &str,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, org_root(conn)?)?;
    if weekday > 6 || hour > 23 {
        return Err(CoreError::Invalid(
            "pick a day of the week and an hour from 0 to 23".into(),
        ));
    }
    let origin = crate::invitations::valid_origin(app_origin)?;
    conn.execute(
        "INSERT INTO digest_setting (id, enabled, weekday, hour, app_origin, updated_by, updated_at_ns)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (id) DO UPDATE SET enabled = excluded.enabled, weekday = excluded.weekday,
             hour = excluded.hour, app_origin = excluded.app_origin, updated_by = excluded.updated_by,
             updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![enabled, weekday, hour, origin, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("digest.schedule")
            .after(format!("{enabled}|{weekday}|{hour}").as_bytes()),
    )?;
    Ok(())
}

/// A recipient: their principal, work email and the time zone they live by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub principal: String,
    pub email: String,
    pub time_zone: String,
}

/// The owner and location managers with a signed-in login and a work email
/// they confirmed: one someone else changed waits until they save Me (#203).
pub fn recipients(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Recipient>> {
    let mut stmt = conn.prepare_cached(
        "SELECT principal, work_email FROM person
         WHERE principal IS NOT NULL AND work_email IS NOT NULL AND work_email != ''
           AND work_email_confirmed = 1
         ORDER BY id LIMIT ?1",
    )?;
    let people = stmt
        .query_map([MAX_RECIPIENTS], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (principal, email) in people {
        let grants = access::active_grants(conn, &principal, now_ns)?;
        // The owner's grant wins; otherwise their first location.
        let pick = grants
            .iter()
            .find(|g| g.role == Role::Owner)
            .or_else(|| grants.iter().find(|g| g.role == Role::LocationManager));
        if let Some(g) = pick {
            let tz: String = conn.query_row(
                "SELECT time_zone FROM node WHERE id = ?1",
                [g.node_id],
                |r| r.get(0),
            )?;
            out.push(Recipient {
                principal,
                email,
                time_zone: tz,
            });
        }
    }
    Ok(out)
}

fn link(origin: Option<&str>, path: &str) -> String {
    match origin {
        Some(o) => format!(" {}{path}", o.trim_end_matches('/')),
        None => String::new(),
    }
}

fn money(c: i64) -> String {
    crate::invoices::money(c)
}

/// The digest for one person: subject and plain text, in their language (#274).
pub fn compose(conn: &Connection, ctx: &Ctx, origin: Option<&str>) -> CoreResult<(String, String)> {
    let h = home::home(conn, ctx)?;
    let lang = mail_text::lang_of(conn, &ctx.actor);
    let tr = |key: &str, vars: &[(&str, &str)]| mail_text::t(lang, key, vars);
    let mut text = String::new();
    let subject = match &h.cash {
        Some(c) => {
            let change = c.week_ago_cents.filter(|w| *w != 0).map(|w| {
                let bp = (c.total_cents - w) * 10_000 / w.abs();
                let pct = format!("{}.{}", bp.abs() / 100, (bp.abs() % 100) / 10);
                tr(
                    if bp >= 0 {
                        "digest.change.up"
                    } else {
                        "digest.change.down"
                    },
                    &[("pct", &pct)],
                )
            });
            let change = change.unwrap_or_default();
            let cash = money(c.total_cents);
            text.push_str(&tr(
                "digest.cash_now",
                &[
                    ("cash", &cash),
                    ("change", &change),
                    ("link", &link(origin, "/home")),
                ],
            ));
            text.push('\n');
            tr(
                "digest.subject.cash",
                &[("cash", &cash), ("change", &change)],
            )
        }
        None => tr("digest.subject.plain", &[]),
    };
    // A remote business has no location health; a remote or mixed one gets
    // its team by state instead or as well (0056).
    let style = crate::work_style::style(conn)?;
    if style != crate::work_style::WorkStyle::Places {
        if let Ok(team) = crate::work_style::team_by_state(conn, ctx) {
            if team.people > 0 {
                text.push('\n');
                text.push_str(&tr(
                    "digest.team",
                    &[
                        ("people", &team.people.to_string()),
                        ("remote", &team.remote.to_string()),
                        ("states", &team.states.to_string()),
                        ("clocked", &team.clocked_in.to_string()),
                        ("link", &link(origin, "/admin/people")),
                    ],
                ));
                text.push('\n');
                for g in &team.groups {
                    let people = g.people.to_string();
                    let line = match (&g.state, &g.place_name) {
                        (Some(st), _) => {
                            let name = crate::work_style::STATES
                                .iter()
                                .find(|x| x.0 == st)
                                .map(|x| x.1)
                                .unwrap_or(st);
                            tr("digest.team.state", &[("state", name), ("people", &people)])
                        }
                        (None, Some(place)) => tr(
                            "digest.team.place",
                            &[("place", place), ("people", &people)],
                        ),
                        _ => continue,
                    };
                    text.push_str(&line);
                    text.push('\n');
                }
            }
        }
    }
    if !h.places.is_empty() && style != crate::work_style::WorkStyle::Remote {
        text.push('\n');
        text.push_str(&tr(
            "digest.by_location",
            &[("link", &link(origin, "/reports"))],
        ));
        text.push('\n');
        for p in &h.places {
            let health = tr(
                // A color word only with data behind it (#575, decision 0074).
                match p.health {
                    home::Health::Green if p.revenue_cents <= 0 => "digest.health.no_data",
                    home::Health::Green if p.target_margin_bp.is_none() => {
                        "digest.health.no_target"
                    }
                    home::Health::Green => "digest.health.green",
                    home::Health::Amber => "digest.health.amber",
                    home::Health::Red => "digest.health.red",
                },
                &[],
            );
            let reason = p
                .reason
                .as_deref()
                .map(|r| format!(": {r}"))
                .unwrap_or_default();
            text.push_str(&tr(
                "digest.place",
                &[
                    ("name", &p.name),
                    ("revenue", &money(p.revenue_cents)),
                    ("expenses", &money(p.expense_cents)),
                    ("health", &health),
                    ("reason", &reason),
                ],
            ));
            text.push('\n');
        }
    }
    for (id, name, _) in crate::home::companies(conn)? {
        let Ok(f) = crate::cash_forecast::forecast(conn, ctx, Some(id)) else {
            continue;
        };
        let (Some(wk), Some(floor), true) = (f.under_floor_week, f.floor_cents, f.with_budget)
        else {
            continue;
        };
        let w = &f.weeks[wk];
        text.push_str(&format!(
            "\n{name}: cash could dip under the {} floor in week {} (week of {}).{}\n",
            money(floor),
            wk + 1,
            w.start,
            link(origin, "/plans?tab=forecast")
        ));
        for (vendor, cents, due) in crate::cash_forecast::bills_in_week(conn, id, &w.start)? {
            text.push_str(&format!(
                "- Bill from {vendor}: {} due {due}\n",
                money(cents)
            ));
        }
    }
    let overs = crate::budget_actual::current_overs(conn, ctx).unwrap_or_default();
    if !overs.is_empty() {
        text.push_str(&format!(
            "\nOver budget this month:{}\n",
            link(origin, "/plans")
        ));
        for o in &overs {
            let note = if o.note.is_empty() {
                String::new()
            } else {
                format!(". Note: {}", o.note)
            };
            text.push_str(&format!("- {}{note}\n", o.sentence()));
        }
    }
    let directives = crate::directives::open_for(conn, ctx).unwrap_or_default();
    if !directives.is_empty() {
        text.push_str(&format!(
            "\nDirectives for you:{}\n",
            link(origin, "/oversight?tab=directives")
        ));
        for d in directives.iter().take(10) {
            let from = d.sender_name.as_deref().unwrap_or("your overseer");
            let late = if d.days_late > 0 {
                format!(", {} days late", d.days_late)
            } else {
                String::new()
            };
            let line = d.text.lines().next().unwrap_or_default();
            text.push_str(&format!(
                "- From {from} at {}: {line} (due {}{late})\n",
                d.node_name, d.due_date
            ));
        }
    }
    if !h.alerts.is_empty() {
        text.push('\n');
        text.push_str(&tr("digest.alerts", &[("link", &link(origin, "/home"))]));
        text.push('\n');
        for a in h.alerts.iter().take(3) {
            text.push_str(&format!("- {}{}\n", a.text, link(origin, &a.path)));
        }
    }
    if !h.needs_you.is_empty() {
        let list: Vec<String> = h
            .needs_you
            .iter()
            .map(|w| {
                let key = match w.kind {
                    home::WaitingKind::Claims => "waiting.claims",
                    home::WaitingKind::Timesheets => "waiting.timesheets",
                    home::WaitingKind::Bills => "waiting.bills",
                    home::WaitingKind::InvoiceCredits => "waiting.credits",
                };
                mail_text::tn(lang, key, w.count as usize)
            })
            .collect();
        text.push('\n');
        text.push_str(&tr(
            "digest.waiting",
            &[
                ("list", &list.join(", ")),
                ("link", &link(origin, "/tasks")),
            ],
        ));
        text.push('\n');
    }
    let week_end = localtime::add_days(&h.today, 7).unwrap_or_default();
    let due: Vec<_> = h
        .coming_up
        .iter()
        .filter(|d| d.overdue || d.due_date <= week_end)
        .collect();
    if !due.is_empty() {
        text.push('\n');
        text.push_str(&tr("digest.due", &[("link", &link(origin, "/bills"))]));
        text.push('\n');
        for d in due.iter().take(10) {
            let day = mail_text::date(lang, &d.due_date);
            let when = if d.overdue {
                tr("digest.overdue", &[("date", &day)])
            } else {
                tr("digest.due_on", &[("date", &day)])
            };
            let key = match d.kind {
                DueKind::Bill => "digest.due.pay",
                DueKind::Invoice => "digest.due.collect",
            };
            text.push_str(&tr(
                key,
                &[
                    ("amount", &money(d.amount_cents)),
                    ("name", &d.name),
                    ("when", &when),
                ],
            ));
            text.push('\n');
        }
    }
    if text.is_empty() {
        text.push_str(&tr("digest.nothing", &[]));
        text.push('\n');
    }
    text.push('\n');
    text.push_str(&tr("digest.footer", &[]));
    text.push('\n');
    Ok((subject, text))
}

/// Sends each recipient's digest when their local day and hour match the
/// schedule, once per local date. Returns how many were queued. Run hourly.
pub fn run(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let s = settings(conn)?;
    if !s.enabled {
        return Ok(0);
    }
    let system = Ctx::system(now_ns);
    let mut sent = 0;
    for r in recipients(conn, now_ns)? {
        let date = localtime::local_date(now_ns, &r.time_zone);
        let day = localtime::day_number(&date).unwrap_or(0);
        if localtime::weekday(day) != i64::from(s.weekday)
            || localtime::local_hour(now_ns, &r.time_zone) != u32::from(s.hour)
        {
            continue;
        }
        let done: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM digest_sent WHERE principal = ?1 AND local_date = ?2)",
            rusqlite::params![&r.principal, &date],
            |x| x.get(0),
        )?;
        if done {
            continue;
        }
        let ctx = Ctx {
            actor: r.principal.clone(),
            now_ns,
        };
        let (subject, text) = match compose(conn, &ctx, s.app_origin.as_deref()) {
            Ok(v) => v,
            Err(CoreError::Denied(_)) => continue,
            Err(e) => return Err(e),
        };
        match crate::email::enqueue(conn, &system, "digest", &r.email, &subject, &text, None) {
            Ok(_) => sent += 1,
            Err(CoreError::Invalid(_)) => continue,
            Err(e) => return Err(e),
        }
        conn.execute(
            "INSERT INTO digest_sent (principal, local_date, sent_at_ns) VALUES (?1, ?2, ?3)",
            rusqlite::params![&r.principal, &date, now_ns as i64],
        )?;
    }
    conn.execute(
        "DELETE FROM digest_sent WHERE sent_at_ns < ?1",
        [now_ns.saturating_sub(90 * 86_400 * 1_000_000_000) as i64],
    )?;
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, Sample, ADMIN, MANAGER, OWNER, STAFF};

    const HOUR: u64 = 3_600_000_000_000;

    /// Nanoseconds at a UTC date and hour.
    fn utc(y: i64, m: u32, d: u32, h: u64) -> u64 {
        (localtime::days_from_civil(y, m, d) as u64) * 24 * HOUR + h * HOUR
    }

    fn people(s: &Sample) {
        for (p, e) in [
            (OWNER, "owner@example.com"),
            (MANAGER, "mai@example.com"),
            (STAFF, "staff@example.com"),
        ] {
            s.conn
                .execute(
                    "INSERT INTO person (principal, display_name, work_email, updated_by, updated_at_ns) VALUES (?1, 'x', ?2, 'test', 0)",
                    rusqlite::params![p, e],
                )
                .unwrap();
        }
    }

    fn queued(s: &Sample) -> Vec<(String, String, String)> {
        let mut st = s.conn.prepare("SELECT to_addr, subject, body_text FROM email_outbox WHERE kind = 'digest' ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn monday_7_am_local_sends_each_recipient_one_digest() {
        let s = sample();
        people(&s);
        // Monday 2026-12-14, 7:30 AM in Chicago (CST) is 13:30 UTC.
        let monday = utc(2026, 12, 14, 13) + HOUR / 2;
        assert_eq!(run(&s.conn, monday - HOUR).unwrap(), 0, "6:30 is too early");
        assert_eq!(
            run(&s.conn, monday).unwrap(),
            2,
            "owner and manager, not staff"
        );
        assert_eq!(run(&s.conn, monday + HOUR / 4).unwrap(), 0, "once per day");
        assert_eq!(run(&s.conn, monday + HOUR).unwrap(), 0);
        assert_eq!(run(&s.conn, monday + 24 * HOUR).unwrap(), 0, "Tuesday");
        assert_eq!(
            run(&s.conn, monday + 7 * 24 * HOUR).unwrap(),
            2,
            "next Monday"
        );
        let mail = queued(&s);
        let to: Vec<_> = mail.iter().take(2).map(|m| m.0.as_str()).collect();
        assert_eq!(to, vec!["owner@example.com", "mai@example.com"]);
        assert!(mail[0].1.starts_with("Your week"));
        assert!(mail[0].2.contains("This month by location"));
    }

    #[test]
    fn a_vietnamese_speaker_gets_the_digest_in_vietnamese() {
        let s = sample();
        people(&s);
        s.conn
            .execute(
                "INSERT INTO user_pref (principal, language, theme, updated_at_ns) VALUES (?1, 'vi', 'system', 0)",
                [MANAGER],
            )
            .unwrap();
        let monday = utc(2026, 12, 14, 13) + HOUR / 2;
        assert_eq!(run(&s.conn, monday).unwrap(), 2);
        let mail = queued(&s);
        let (owner, mai) = (&mail[0], &mail[1]);
        // English is unchanged; Vietnamese for the manager who chose it.
        assert!(owner.1.starts_with("Your week") && owner.2.contains("This month by location"));
        assert!(
            mai.1.starts_with("Tuần của bạn") || mai.1 == "Tóm tắt tuần của bạn",
            "{}",
            mai.1
        );
        assert!(mai.2.contains("Tháng này theo địa điểm"), "{}", mai.2);
        assert!(mai.2.contains("Bạn nhận bản tóm tắt này mỗi tuần"));
        assert!(!mai.2.contains("This month by location"));
    }

    #[test]
    fn an_email_someone_else_changed_gets_no_digest_until_confirmed() {
        let s = sample();
        people(&s);
        s.conn
            .execute(
                "UPDATE person SET work_email_confirmed = 0 WHERE principal = ?1",
                [MANAGER],
            )
            .unwrap();
        let who: Vec<_> = recipients(&s.conn, crate::fixture::NOW)
            .unwrap()
            .into_iter()
            .map(|r| r.email)
            .collect();
        assert_eq!(who, vec!["owner@example.com"], "#203");
    }

    #[test]
    fn daylight_saving_follows_the_local_clock() {
        let s = sample();
        people(&s);
        // Monday 2026-03-09, the day after clocks go forward: 7 AM CDT is 12:00 UTC.
        assert_eq!(run(&s.conn, utc(2026, 3, 9, 13)).unwrap(), 0, "8 AM local");
        assert_eq!(run(&s.conn, utc(2026, 3, 9, 12) + HOUR / 2).unwrap(), 2);
    }

    #[test]
    fn admins_set_the_schedule_and_links_use_the_app_address() {
        let s = sample();
        people(&s);
        let at = |who: &str| Ctx {
            actor: who.into(),
            now_ns: utc(2026, 12, 1, 12),
        };
        assert!(set(&s.conn, &at(MANAGER), true, 2, 8, "https://app.icp0.io").is_err());
        assert!(matches!(
            set(&s.conn, &at(ADMIN), true, 7, 8, "https://app.icp0.io"),
            Err(CoreError::Invalid(_))
        ));
        assert!(set(&s.conn, &at(ADMIN), true, 2, 8, "https://evil.example.com").is_err());
        set(&s.conn, &at(ADMIN), true, 2, 8, "https://app.icp0.io").unwrap();
        assert_eq!(
            get(&s.conn, &at(OWNER)).unwrap(),
            Settings {
                enabled: true,
                weekday: 2,
                hour: 8,
                app_origin: Some("https://app.icp0.io".into())
            }
        );
        // Wednesday 2026-12-16, 8:10 AM in Chicago.
        let wed = utc(2026, 12, 16, 14) + HOUR / 6;
        assert_eq!(run(&s.conn, wed).unwrap(), 2);
        assert!(queued(&s)[0].2.contains("https://app.icp0.io/home"));
        set(&s.conn, &at(ADMIN), false, 2, 8, "https://app.icp0.io").unwrap();
        assert_eq!(run(&s.conn, wed + 7 * 24 * HOUR).unwrap(), 0, "turned off");
    }

    #[test]
    fn a_manager_digest_covers_only_their_location() {
        let s = sample();
        people(&s);
        let ctx = Ctx {
            actor: MANAGER.into(),
            now_ns: utc(2026, 12, 14, 13),
        };
        let (subject, text) = compose(&s.conn, &ctx, None).unwrap();
        assert_eq!(
            subject, "Your week at a glance",
            "no company cash for a manager"
        );
        let l2: String = s
            .conn
            .query_row("SELECT name FROM node WHERE id = ?1", [s.location_2], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!text.contains(&l2));
    }

    #[test]
    fn a_place_with_no_sales_is_not_called_on_track() {
        let s = sample();
        people(&s);
        let ctx = Ctx {
            actor: OWNER.into(),
            now_ns: utc(2026, 12, 14, 13),
        };
        let (_, text) = compose(&s.conn, &ctx, None).unwrap();
        assert!(text.contains("(no sales yet"), "{text}");
        assert!(!text.contains("(on track"), "{text}");
    }

    #[test]
    fn a_remote_business_gets_its_team_by_state_instead_of_locations() {
        let s = sample();
        people(&s);
        let ctx = Ctx {
            actor: OWNER.into(),
            now_ns: utc(2026, 12, 14, 13),
        };
        let (_, places) = compose(&s.conn, &ctx, None).unwrap();
        assert!(!places.contains("Your team"));
        crate::work_style::set(&s.conn, &ctx, crate::work_style::WorkStyle::Remote).unwrap();
        s.conn
            .execute(
                "INSERT INTO job (person_id, company_id, start_date, pay_type, updated_by,
                     updated_at_ns, work_mode, work_state, time_zone)
                 SELECT id, ?1, '2026-01-05', 'hourly', 'test', 0, 'remote', 'WA',
                     'America/Los_Angeles' FROM person WHERE principal = ?2",
                rusqlite::params![s.company_a, STAFF],
            )
            .unwrap();
        let (_, remote) = compose(&s.conn, &ctx, None).unwrap();
        assert!(remote.contains("Your team:"), "{remote}");
        assert!(remote.contains("- Remote in Washington: 1"), "{remote}");
        assert!(!remote.contains("This month by location"));
        crate::work_style::set(&s.conn, &ctx, crate::work_style::WorkStyle::Mixed).unwrap();
        let (_, mixed) = compose(&s.conn, &ctx, None).unwrap();
        assert!(mixed.contains("Your team:"));
    }
}
