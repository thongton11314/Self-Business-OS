//! Today at one place, for the map's hover card (#549; mockup board 60c,
//! decision 0073 #5).
//!
//! What a B2C owner checks first when they point at a storefront: sales so far
//! against a usual day of the same weekday, who is working against who was
//! scheduled, and labor so far as a share of sales. Each part is shown only to
//! someone whose grants reach it at that place, and a part with no data stays
//! empty rather than showing zero. Read on hover, so the map itself stays as
//! cheap as before.

use crate::access::{self, cap};
use crate::{localtime, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Weeks of the same weekday averaged for "usual".
pub const USUAL_WEEKS: i64 = 8;
/// Names listed for people scheduled now but not clocked in.
pub const MAX_NOT_IN: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceToday {
    pub node_id: i64,
    /// The place's local date, YYYY-MM-DD.
    pub day: String,
    /// Net sales so far today; None without access or without a point of sale.
    pub sales_cents: Option<i64>,
    /// Average full-day sales on this weekday over the last 8 weeks, counting
    /// only days that had sales.
    pub usual_sales_cents: Option<i64>,
    /// Clocked in here now; None without access to time.
    pub on_now: Option<u32>,
    /// Published shifts here that cover this moment.
    pub scheduled_now: Option<u32>,
    /// Scheduled now but not clocked in (first few names); only for people
    /// who manage the schedule here.
    pub not_in: Vec<String>,
    /// Hours worked here today at the job titles' cost rates; None without
    /// access, without hours or without any rate.
    pub labor_cents: Option<i64>,
    /// This month's labor as a share of revenue, from the books.
    pub month_labor_bp: Option<i64>,
}

fn tz_of(conn: &Connection, node: i64) -> CoreResult<String> {
    conn.query_row(
        "SELECT c.time_zone FROM node n JOIN node c ON c.id = n.legal_entity_id
         WHERE n.id = ?1 AND n.kind IN ('holding_office', 'head_office', 'location')
           AND n.status = 'active'",
        [node],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("place {node}")))
}

/// Today at `node`, shaped by the caller's grants there.
pub fn today(conn: &Connection, ctx: &Ctx, node: i64) -> CoreResult<PlaceToday> {
    let tz = tz_of(conn, node)?;
    let sales = access::allows(conn, ctx, cap::SALES_READ, node);
    let time = access::allows(conn, ctx, cap::TIME_READ, node);
    let reports = access::allows(conn, ctx, cap::REPORTS_READ, node)
        || access::allows(conn, ctx, cap::LEDGER_READ, node);
    if !(sales || time || reports) {
        return Err(CoreError::Denied(format!("place {node}")));
    }
    let day = localtime::local_date(ctx.now_ns, &tz);
    let mut out = PlaceToday {
        node_id: node,
        day: day.clone(),
        ..Default::default()
    };

    if sales {
        let has_pos: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pos_connection WHERE unit_id = ?1)
                 OR EXISTS(SELECT 1 FROM pos_order WHERE unit_id = ?1)",
            [node],
            |r| r.get(0),
        )?;
        if has_pos {
            let earliest = localtime::add_days(&day, -7 * USUAL_WEEKS).unwrap_or_default();
            let mut stmt = conn.prepare_cached(
                "SELECT for_day, SUM(amount_cents) FROM pos_entry
                 WHERE unit_id = ?1 AND business_day >= ?2 AND bucket = 'sales'
                 GROUP BY for_day",
            )?;
            let by_day = stmt
                .query_map(rusqlite::params![node, earliest], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let same: Vec<String> = (1..=USUAL_WEEKS)
                .filter_map(|w| localtime::add_days(&day, -7 * w))
                .collect();
            out.sales_cents = Some(
                by_day
                    .iter()
                    .filter(|(d, _)| *d == day)
                    .map(|(_, v)| v)
                    .sum(),
            );
            let past: Vec<i64> = by_day
                .iter()
                .filter(|(d, v)| same.contains(d) && *v > 0)
                .map(|(_, v)| *v)
                .collect();
            if !past.is_empty() {
                out.usual_sales_cents = Some(past.iter().sum::<i64>() / past.len() as i64);
            }
        }
    }

    if time {
        let now = ctx.now_ns as i64;
        let on: u32 = conn.query_row(
            "SELECT COUNT(*) FROM time_entry WHERE place_id = ?1 AND ended_at_ns IS NULL",
            [node],
            |r| r.get(0),
        )?;
        let scheduled: u32 = conn.query_row(
            "SELECT COUNT(DISTINCT person_id) FROM shift
             WHERE place_id = ?1 AND day IN (?2, ?3) AND published = 1
               AND start_ns <= ?4 AND end_ns > ?4",
            rusqlite::params![
                node,
                day,
                localtime::add_days(&day, -1).unwrap_or_default(),
                now
            ],
            |r| r.get(0),
        )?;
        out.on_now = Some(on);
        out.scheduled_now = Some(scheduled);
        if access::allows(conn, ctx, cap::TIME_MANAGE, node) {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT p.display_name FROM shift s JOIN person p ON p.id = s.person_id
                 WHERE s.place_id = ?1 AND s.day IN (?2, ?3) AND s.published = 1
                   AND s.start_ns <= ?4 AND s.end_ns > ?4
                   AND NOT EXISTS (SELECT 1 FROM time_entry t
                                   WHERE t.person_id = s.person_id AND t.ended_at_ns IS NULL)
                 ORDER BY s.start_ns, p.display_name LIMIT ?5",
            )?;
            out.not_in = stmt
                .query_map(
                    rusqlite::params![
                        node,
                        day,
                        localtime::add_days(&day, -1).unwrap_or_default(),
                        now,
                        MAX_NOT_IN as i64
                    ],
                    |r| r.get::<_, String>(0),
                )?
                .collect::<Result<Vec<_>, _>>()?;
        }
    }

    if reports {
        let start = localtime::local_ns(&day, 0, &tz).unwrap_or(0) as i64;
        let now = ctx.now_ns as i64;
        let (labor, rated): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM((MIN(COALESCE(t.ended_at_ns, ?3), ?3) - MAX(t.started_at_ns, ?2))
                                 * jt.cost_rate_cents / 3600000000000), 0),
                    COUNT(jt.cost_rate_cents)
             FROM time_entry t JOIN job j ON j.id = t.job_id
             LEFT JOIN job_title jt ON jt.id = j.job_title_id AND jt.pay_type = 'hourly'
             WHERE t.place_id = ?1 AND t.started_at_ns < ?3
               AND COALESCE(t.ended_at_ns, ?3) > ?2",
            rusqlite::params![node, start, now],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if rated > 0 {
            out.labor_cents = Some(labor);
        }
        let company: i64 = conn.query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [node],
            |r| r.get(0),
        )?;
        let (revenue, _, month_labor) =
            crate::home::month_of(conn, company, Some(node), crate::home::period_of(&day))?;
        if revenue > 0 {
            out.month_labor_bp = Some(month_labor * 10_000 / revenue);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, OWNER, STAFF};

    /// 2026-12-11 (a Friday) mid-afternoon in Chicago.
    const NOW: u64 = 1_797_021_000_000_000_000;

    fn at(who: &str) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: NOW,
        }
    }

    fn sale(conn: &Connection, unit: i64, day: &str, cents: i64, n: u32) {
        conn.execute(
            "INSERT INTO pos_entry (unit_id, external_id, bucket, for_day, business_day, amount_cents, created_at_ns)
             VALUES (?1, ?2, 'sales', ?3, ?3, ?4, 0)",
            rusqlite::params![unit, format!("o{n}"), day, cents],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO pos_order (unit_id, external_id, business_day, total_cents) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![unit, format!("o{n}"), day, cents],
        )
        .unwrap();
    }

    #[test]
    fn sales_today_compare_with_the_same_weekday_and_skip_empty_days() {
        let s = sample();
        let day = localtime::local_date(NOW, "America/Chicago");
        sale(&s.conn, s.location_1, &day, 124_000, 1);
        // Two of the last eight Fridays had sales; another weekday is ignored.
        sale(
            &s.conn,
            s.location_1,
            &localtime::add_days(&day, -7).unwrap(),
            150_000,
            2,
        );
        sale(
            &s.conn,
            s.location_1,
            &localtime::add_days(&day, -14).unwrap(),
            152_000,
            3,
        );
        sale(
            &s.conn,
            s.location_1,
            &localtime::add_days(&day, -3).unwrap(),
            999_000,
            4,
        );
        sale(
            &s.conn,
            s.location_1,
            &localtime::add_days(&day, -63).unwrap(),
            999_000,
            5,
        );
        let t = today(&s.conn, &at(OWNER), s.location_1).unwrap();
        assert_eq!(t.day, day);
        assert_eq!(t.sales_cents, Some(124_000));
        assert_eq!(t.usual_sales_cents, Some(151_000));
        // No point of sale: sales stay empty, not zero.
        let t = today(&s.conn, &at(OWNER), s.location_2).unwrap();
        assert_eq!(t.sales_cents, None);
        assert_eq!(t.usual_sales_cents, None);
    }

    #[test]
    fn a_stranger_or_a_job_site_gets_nothing() {
        let s = sample();
        assert!(matches!(
            today(&s.conn, &at("stranger-principal"), s.location_1),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            today(&s.conn, &at(OWNER), s.company_a),
            Err(CoreError::NotFound(_))
        ));
        // Staff see what their grants reach and never a teammate's name.
        if let Ok(t) = today(&s.conn, &at(STAFF), s.location_1) {
            assert!(t.not_in.is_empty());
        }
    }

    #[test]
    fn who_is_working_who_is_late_and_labor_so_far() {
        let s = sample();
        let c = &s.conn;
        let day = localtime::local_date(NOW, "America/Chicago");
        c.execute(
            "INSERT INTO job_title (id, name, pay_type, billable, cost_rate_cents, default_role, updated_by, updated_at_ns)
             VALUES (900, 'Nail tech', 'hourly', 0, 2000, 'staff', 'x', 0)",
            [],
        )
        .unwrap();
        for (id, name) in [(901, "Mai"), (902, "Linh"), (903, "Anh")] {
            c.execute(
                "INSERT INTO person (id, display_name, updated_by, updated_at_ns) VALUES (?1, ?2, 'x', 0)",
                rusqlite::params![id, name],
            )
            .unwrap();
            c.execute(
                "INSERT INTO job (id, person_id, company_id, location_id, job_title_id, start_date, pay_type, updated_by, updated_at_ns)
                 VALUES (?1, ?1, ?2, ?3, 900, '2026-01-01', 'hourly', 'x', 0)",
                rusqlite::params![id, s.company_a, s.location_1],
            )
            .unwrap();
        }
        let hour = 3_600_000_000_000i64;
        let now = NOW as i64;
        // Mai and Linh are scheduled now; Anh's shift ended.
        for (person, from, to) in [
            (901, now - hour, now + hour),
            (902, now - 2 * hour, now + hour),
            (903, now - 4 * hour, now - hour),
        ] {
            c.execute(
                "INSERT INTO shift (place_id, person_id, day, start_min, end_min, start_ns, end_ns, published, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, 0, 60, ?4, ?5, 1, 'x', 0)",
                rusqlite::params![s.location_1, person, day, from, to],
            )
            .unwrap();
        }
        // Linh clocked in two hours ago; Anh worked three hours and left.
        for (person, from, to) in [
            (902, now - 2 * hour, None),
            (903, now - 4 * hour, Some(now - hour)),
        ] {
            c.execute(
                "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, ended_at_ns, created_by, updated_by, updated_at_ns)
                 VALUES (?1, ?1, ?2, ?3, ?4, 'x', 'x', 0)",
                rusqlite::params![person, s.location_1, from, to],
            )
            .unwrap();
        }
        let t = today(c, &at(OWNER), s.location_1).unwrap();
        assert_eq!(t.on_now, Some(1));
        assert_eq!(t.scheduled_now, Some(2));
        assert_eq!(t.not_in, vec!["Mai".to_string()]);
        // Five hours at $20.
        assert_eq!(t.labor_cents, Some(10_000));
        // Another place has no hours and no rate: labor stays empty.
        assert_eq!(
            today(c, &at(OWNER), s.location_2).unwrap().labor_cents,
            None
        );
    }
}
