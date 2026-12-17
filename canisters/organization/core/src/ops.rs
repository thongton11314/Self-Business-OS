//! Admin operations (#73; design doc module 1 "Admin portal" and "Incident
//! response"; decisions 0002 #5 to #7, 0003 #8 and #22, 0017 #3).
//!
//! - **Freeze:** the owner switches the app to read-only. Every change is
//!   refused with a clear message (the canister checks it before any method
//!   runs); reads keep working and timer jobs pause until it is lifted.
//! - **Retention:** how long each kind of record is kept, at or above its
//!   floor. Financial and payroll records have a 7-year legal floor that can't
//!   be lowered. Nothing is deleted yet: the oldest records are months old, and
//!   the purge job comes with the first records that reach their limit.
//! - **Session length:** per role, 1 to 24 hours. The browser asks Internet
//!   Identity for a sign-in that long (decision 0003 #8; design doc S14).
//! - **Hosting health:** cycles balance, daily burn from one sample a day,
//!   days left, and storage, with alerts at 90 and 30 days.

use crate::access::{self, cap, Role};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const DAY_NS: u64 = 24 * 3600 * 1_000_000_000;
pub const MAX_REASON: usize = 300;

// ---------------------------------------------------------------- freeze

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Freeze {
    pub frozen: bool,
    pub reason: Option<String>,
    pub by: Option<String>,
    pub at_ns: Option<u64>,
}

/// The message every refused change carries while the app is frozen.
pub const FROZEN: &str =
    "The app is read-only for now: the owner froze changes. You can still view everything.";

pub fn freeze_state(conn: &Connection) -> CoreResult<Freeze> {
    let row = conn
        .query_row(
            "SELECT frozen, reason, by_principal, at_ns FROM ops_freeze WHERE id = 1",
            [],
            |r| {
                Ok(Freeze {
                    frozen: r.get::<_, i64>(0)? != 0,
                    reason: r.get(1)?,
                    by: r.get(2)?,
                    at_ns: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or(Freeze {
        frozen: false,
        reason: None,
        by: None,
        at_ns: None,
    }))
}

pub fn is_frozen(conn: &Connection) -> bool {
    freeze_state(conn).map(|f| f.frozen).unwrap_or(false)
}

fn root(conn: &Connection) -> CoreResult<i64> {
    conn.query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))
}

/// True if the caller holds the Owner role at the organization now.
pub fn is_owner(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    let top = root(conn)?;
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| g.role == Role::Owner && g.node_id == top))
}

/// True if the caller holds the owner's powers now: Owner or Global Admin at
/// the organization (decision 0086). Use this for what someone may do; use
/// [`is_owner`] only for ownership itself (handover, removal, who is emailed).
pub fn has_owner_powers(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    let top = root(conn)?;
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| g.role.is_top() && g.node_id == top))
}

/// Everyone who holds the owner's powers now (Owner or Global Admin at the
/// organization), sorted, each once, leaving out `except`. Approval tasks that
/// wait on "the owner" go to all of them (0086).
pub fn top_principals(conn: &Connection, now_ns: u64, except: &str) -> CoreResult<Vec<String>> {
    let top = root(conn)?;
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT principal FROM access_grant
         WHERE role IN ('owner', 'admin') AND node_id = ?1 AND revoked_at_ns IS NULL
           AND valid_from_ns <= ?2 AND (valid_to_ns IS NULL OR valid_to_ns > ?2)
           AND principal != ?3
         ORDER BY principal",
    )?;
    let rows = stmt.query_map(rusqlite::params![top, now_ns as i64, except], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn set_freeze_row(conn: &Connection, ctx: &Ctx, on: bool, reason: Option<&str>) -> CoreResult<()> {
    let reason = reason.map(str::trim).filter(|r| !r.is_empty());
    if reason.is_some_and(|r| r.chars().count() > MAX_REASON) {
        return Err(CoreError::Invalid(format!(
            "keep the reason under {MAX_REASON} characters"
        )));
    }
    conn.execute(
        "INSERT INTO ops_freeze (id, frozen, reason, by_principal, at_ns) VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET frozen = ?1, reason = ?2, by_principal = ?3, at_ns = ?4",
        rusqlite::params![on as i64, reason, &ctx.actor, ctx.now_ns as i64],
    )?;
    let ev = audit::Event::ok(if on { "ops.freeze" } else { "ops.unfreeze" }).node(root(conn)?);
    audit::record(conn, ctx, &ev)?;
    Ok(())
}

/// Turns the read-only freeze on or off. The owner only.
pub fn set_freeze(
    conn: &Connection,
    ctx: &Ctx,
    on: bool,
    reason: Option<&str>,
) -> CoreResult<Freeze> {
    if !has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin can freeze or unfreeze the app".into(),
        ));
    }
    set_freeze_row(conn, ctx, on, reason)?;
    freeze_state(conn)
}

/// The same switch for a canister controller (incident response step 1, when
/// the owner's sign-in may be the problem). The caller is checked by the canister.
pub fn set_freeze_by_controller(
    conn: &Connection,
    ctx: &Ctx,
    on: bool,
    reason: Option<&str>,
) -> CoreResult<Freeze> {
    set_freeze_row(conn, ctx, on, reason)?;
    freeze_state(conn)
}

// ---------------------------------------------------------------- retention

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordType {
    /// Journals, bills, invoices, bank lines, receipts, expense claims.
    Financial,
    /// Pay, timesheets used for pay, tax forms.
    Payroll,
    /// Every change and refusal.
    AuditTrail,
    /// Customer records (first name, visits, contact details).
    Customers,
    /// Documents that are not receipts or statements.
    Documents,
}

impl RecordType {
    pub const ALL: [RecordType; 5] = [
        RecordType::Financial,
        RecordType::Payroll,
        RecordType::AuditTrail,
        RecordType::Customers,
        RecordType::Documents,
    ];

    pub fn key(self) -> &'static str {
        match self {
            RecordType::Financial => "financial",
            RecordType::Payroll => "payroll",
            RecordType::AuditTrail => "audit_trail",
            RecordType::Customers => "customers",
            RecordType::Documents => "documents",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == k)
    }

    /// The fewest years allowed. Financial and payroll: the 7-year legal floor
    /// (decision 0002 #7). The audit trail follows the records it explains.
    pub fn floor_years(self) -> u32 {
        match self {
            RecordType::Financial | RecordType::Payroll | RecordType::AuditTrail => 7,
            RecordType::Customers | RecordType::Documents => 1,
        }
    }

    pub fn default_years(self) -> u32 {
        match self {
            RecordType::Customers => 3,
            _ => 7,
        }
    }
}

pub const MAX_YEARS: u32 = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retention {
    pub record_type: RecordType,
    pub years: u32,
    pub floor_years: u32,
}

fn may_manage(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    let top = root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, top)?;
    Ok(top)
}

pub fn retention(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Retention>> {
    may_manage(conn, ctx)?;
    RecordType::ALL
        .into_iter()
        .map(|t| {
            let years: Option<i64> = conn
                .query_row(
                    "SELECT years FROM retention WHERE record_type = ?1",
                    [t.key()],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(Retention {
                record_type: t,
                years: years.map(|y| y as u32).unwrap_or(t.default_years()),
                floor_years: t.floor_years(),
            })
        })
        .collect()
}

/// Sets how many years a kind of record is kept (admins and the owner).
pub fn set_retention(conn: &Connection, ctx: &Ctx, t: RecordType, years: u32) -> CoreResult<()> {
    let top = may_manage(conn, ctx)?;
    if years < t.floor_years() {
        return Err(CoreError::Invalid(format!(
            "{} records must be kept at least {} years",
            t.key().replace('_', " "),
            t.floor_years()
        )));
    }
    if years > MAX_YEARS {
        return Err(CoreError::Invalid(format!(
            "keep records at most {MAX_YEARS} years"
        )));
    }
    conn.execute(
        "INSERT INTO retention (record_type, years, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (record_type) DO UPDATE SET years = ?2, updated_by = ?3, updated_at_ns = ?4",
        rusqlite::params![t.key(), years as i64, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ops.retention")
            .node(top)
            .record(&format!("retention:{}", t.key())),
    )?;
    Ok(())
}

// ---------------------------------------------------------------- sessions

pub const MIN_HOURS: u32 = 1;
pub const MAX_HOURS: u32 = 24;

/// Owner, Admin and HR: 1 hour by default; everyone else 8 (decision 0003 #8).
pub fn default_hours(role: Role) -> u32 {
    match role {
        Role::Owner | Role::Admin | Role::HrManager => 1,
        _ => 8,
    }
}

fn hours_of(conn: &Connection, role: Role) -> CoreResult<u32> {
    let h: Option<i64> = conn
        .query_row(
            "SELECT hours FROM session_length WHERE role = ?1",
            [role.key()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(h.map(|h| h as u32).unwrap_or(default_hours(role)))
}

/// Session length for every role.
pub fn sessions(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<(Role, u32)>> {
    may_manage(conn, ctx)?;
    Role::ALL
        .into_iter()
        .map(|r| Ok((r, hours_of(conn, r)?)))
        .collect()
}

/// Sets a role's session length (admins and the owner).
pub fn set_session(conn: &Connection, ctx: &Ctx, role: Role, hours: u32) -> CoreResult<()> {
    let top = may_manage(conn, ctx)?;
    if !(MIN_HOURS..=MAX_HOURS).contains(&hours) {
        return Err(CoreError::Invalid(format!(
            "a session lasts {MIN_HOURS} to {MAX_HOURS} hours"
        )));
    }
    conn.execute(
        "INSERT INTO session_length (role, hours, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (role) DO UPDATE SET hours = ?2, updated_by = ?3, updated_at_ns = ?4",
        rusqlite::params![role.key(), hours as i64, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ops.session_length")
            .node(top)
            .record(&format!("role:{}", role.key())),
    )?;
    Ok(())
}

/// The caller's session length: the shortest of the roles they hold now, or
/// the staff default with none.
pub fn my_session_hours(conn: &Connection, principal: &str, now_ns: u64) -> CoreResult<u32> {
    let grants = access::active_grants(conn, principal, now_ns)?;
    let mut out: Option<u32> = None;
    for g in grants {
        let h = hours_of(conn, g.role)?;
        out = Some(out.map_or(h, |o| o.min(h)));
    }
    Ok(out.unwrap_or(default_hours(Role::Staff)))
}

// ---------------------------------------------------------------- hosting health

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    /// Under 90 days of cycles left.
    Watch,
    /// Under 30 days left.
    Urgent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Measured {
    pub cycles: u128,
    pub stable_bytes: u64,
    pub heap_bytes: u64,
    pub database_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hosting {
    pub measured: Measured,
    /// Typical cycles burned per day over the last week ([`burn`]).
    pub burn_per_day: Option<u128>,
    pub days_left: Option<u64>,
    pub level: Level,
    pub samples: u32,
    pub frozen: Freeze,
}

/// Records today's cycles balance, once a day (the timer calls this).
pub fn sample(conn: &Connection, now_ns: u64, cycles: u128) -> CoreResult<bool> {
    let day = (now_ns / DAY_NS) as i64;
    let n = conn.execute(
        "INSERT INTO cycles_sample (day, at_ns, cycles) VALUES (?1, ?2, ?3) ON CONFLICT (day) DO NOTHING",
        rusqlite::params![day, now_ns as i64, cycles.min(i64::MAX as u128) as i64],
    )?;
    conn.execute("DELETE FROM cycles_sample WHERE day < ?1", [day - 60])?;
    Ok(n > 0)
}

/// Notes an upgrade (post_upgrade calls this), so its one-off cost is not
/// read as daily burn.
pub fn record_upgrade(conn: &Connection, now_ns: u64) -> CoreResult<()> {
    conn.execute(
        "INSERT INTO upgrade_log (at_ns) VALUES (?1) ON CONFLICT DO NOTHING",
        [now_ns as i64],
    )?;
    conn.execute(
        "DELETE FROM upgrade_log WHERE at_ns < ?1",
        [now_ns.saturating_sub(60 * DAY_NS) as i64],
    )?;
    Ok(())
}

/// Typical burn per day over the last week of samples (#477):
/// - a stretch between two samples is left out when a top-up raised the
///   balance or an upgrade happened in it (a deploy costs 30-60B at once);
/// - of the stretches left, the burn is their median daily rate, weighted by
///   length, so a one-off burst (a big import, a scenario run) does not set
///   days left, while a rise that lasts most of the week does.
pub fn burn(
    samples: &[(u64, u128)],
    upgrades: &[u64],
    now_ns: u64,
    cycles_now: u128,
) -> Option<u128> {
    let mut pts: Vec<(u64, u128)> = samples.to_vec();
    pts.push((now_ns, cycles_now));
    let pts: Vec<_> = pts
        .into_iter()
        .filter(|(at, _)| now_ns.saturating_sub(*at) <= 8 * DAY_NS)
        .collect();
    let mut rates: Vec<(u128, u64)> = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.0 <= a.0 || b.1 > a.1 || upgrades.iter().any(|u| *u > a.0 && *u <= b.0) {
            continue;
        }
        let ns = b.0 - a.0;
        rates.push(((a.1 - b.1) * DAY_NS as u128 / ns as u128, ns));
    }
    let total: u64 = rates.iter().map(|r| r.1).sum();
    if total < DAY_NS / 2 {
        return None;
    }
    rates.sort();
    let mut seen = 0u64;
    rates
        .into_iter()
        .find(|(_, ns)| {
            seen += ns;
            seen * 2 >= total
        })
        .map(|r| r.0)
}

pub fn level(days_left: Option<u64>) -> Level {
    match days_left {
        Some(d) if d < 30 => Level::Urgent,
        Some(d) if d < 90 => Level::Watch,
        _ => Level::Ok,
    }
}

/// Hosting health for admins and the owner.
fn samples(conn: &Connection) -> CoreResult<Vec<(u64, u128)>> {
    let mut stmt = conn.prepare_cached("SELECT at_ns, cycles FROM cycles_sample ORDER BY day")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u128))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn upgrades(conn: &Connection) -> CoreResult<Vec<u64>> {
    let mut stmt = conn.prepare_cached("SELECT at_ns FROM upgrade_log ORDER BY at_ns")?;
    let rows = stmt
        .query_map([], |r| Ok(r.get::<_, i64>(0)? as u64))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Burn per day and days left at this balance, from the daily samples.
pub fn outlook(
    conn: &Connection,
    now_ns: u64,
    cycles: u128,
) -> CoreResult<(Option<u128>, Option<u64>)> {
    let burn = burn(&samples(conn)?, &upgrades(conn)?, now_ns, cycles);
    let days_left = burn
        .filter(|b| *b > 0)
        .map(|b| (cycles / b).min(u64::MAX as u128) as u64);
    Ok((burn, days_left))
}

pub fn hosting(conn: &Connection, ctx: &Ctx, m: Measured) -> CoreResult<Hosting> {
    may_manage(conn, ctx)?;
    let samples = samples(conn)?;
    let (burn, days_left) = outlook(conn, ctx.now_ns, m.cycles)?;
    Ok(Hosting {
        level: level(days_left),
        burn_per_day: burn,
        days_left,
        samples: samples.len() as u32,
        frozen: freeze_state(conn)?,
        measured: m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample as org, ADMIN, HR, NOW, OWNER, STAFF};

    #[test]
    fn only_the_owner_freezes_and_it_is_audited() {
        let s = org();
        assert!(!is_frozen(&s.conn));
        assert!(matches!(
            set_freeze(&s.conn, &ctx(HR), true, None),
            Err(CoreError::Denied(_))
        ));
        assert!(!is_frozen(&s.conn));
        // A Global Admin holds the owner's powers (0088).
        set_freeze(&s.conn, &ctx(ADMIN), true, None).unwrap();
        set_freeze(&s.conn, &ctx(ADMIN), false, None).unwrap();
        let f = set_freeze(&s.conn, &ctx(OWNER), true, Some("lost laptop")).unwrap();
        assert!(f.frozen && f.reason.as_deref() == Some("lost laptop"));
        assert!(is_frozen(&s.conn));
        set_freeze(&s.conn, &ctx(OWNER), false, None).unwrap();
        assert!(!is_frozen(&s.conn));
        let n: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action IN ('ops.freeze', 'ops.unfreeze')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 4);
    }

    #[test]
    fn retention_keeps_the_seven_year_floor() {
        let s = org();
        let e = set_retention(&s.conn, &ctx(ADMIN), RecordType::Financial, 5).unwrap_err();
        assert!(
            matches!(e, CoreError::Invalid(ref m) if m.contains("at least 7 years")),
            "{e:?}"
        );
        set_retention(&s.conn, &ctx(ADMIN), RecordType::Financial, 10).unwrap();
        set_retention(&s.conn, &ctx(ADMIN), RecordType::Customers, 2).unwrap();
        assert!(set_retention(&s.conn, &ctx(ADMIN), RecordType::Payroll, 6).is_err());
        assert!(set_retention(&s.conn, &ctx(ADMIN), RecordType::Documents, 51).is_err());
        assert!(matches!(
            set_retention(&s.conn, &ctx(STAFF), RecordType::Customers, 5),
            Err(CoreError::Denied(_))
        ));
        let r = retention(&s.conn, &ctx(OWNER)).unwrap();
        let years = |t| r.iter().find(|x| x.record_type == t).unwrap().years;
        assert_eq!(
            (
                years(RecordType::Financial),
                years(RecordType::Customers),
                years(RecordType::Payroll)
            ),
            (10, 2, 7)
        );
    }

    #[test]
    fn session_length_is_the_shortest_role_held() {
        let s = org();
        assert_eq!(my_session_hours(&s.conn, OWNER, NOW).unwrap(), 1);
        assert_eq!(my_session_hours(&s.conn, STAFF, NOW).unwrap(), 8);
        assert_eq!(my_session_hours(&s.conn, HR, NOW).unwrap(), 1);
        set_session(&s.conn, &ctx(ADMIN), Role::HrManager, 4).unwrap();
        assert_eq!(my_session_hours(&s.conn, HR, NOW).unwrap(), 4);
        assert!(set_session(&s.conn, &ctx(ADMIN), Role::Owner, 25).is_err());
        assert!(set_session(&s.conn, &ctx(ADMIN), Role::Owner, 0).is_err());
        assert!(matches!(
            set_session(&s.conn, &ctx(HR), Role::HrManager, 8),
            Err(CoreError::Denied(_))
        ));
        let all = sessions(&s.conn, &ctx(OWNER)).unwrap();
        assert_eq!(all.len(), 8);
    }

    #[test]
    fn burn_ignores_top_ups_and_alerts_at_90_and_30_days() {
        let d = DAY_NS;
        let now = 10 * d;
        let t = 1_000_000_000_000u128;
        // 3T, then 2.9T, top-up to 4T, then 3.9T: 0.1T a day.
        let samples = [
            (now - 3 * d, 3 * t),
            (now - 2 * d, 3 * t - t / 10),
            (now - d, 4 * t),
        ];
        assert_eq!(burn(&samples, &[], now, 4 * t - t / 10), Some(t / 10));
        assert_eq!(burn(&[], &[], now, t), None);
        assert_eq!(level(Some(120)), Level::Ok);
        assert_eq!(level(Some(89)), Level::Watch);
        assert_eq!(level(Some(29)), Level::Urgent);
        assert_eq!(level(None), Level::Ok);
    }

    #[test]
    fn burn_leaves_out_upgrades_and_one_off_bursts() {
        let d = DAY_NS;
        let now = 20 * d;
        let t = 1_000_000_000_000u128;
        let b = t / 1000; // 1B
                          // A week at 3B a day, with three deploy-heavy days of 800B each.
        let spend = [3, 800, 800, 800, 3, 3, 3];
        let mut bal = 4 * t;
        let mut samples = Vec::new();
        for (i, s) in spend.iter().enumerate() {
            samples.push((now - (7 - i as u64) * d, bal));
            bal -= *s * b;
        }
        // Staging on Dec 15: the old deploy days are not in the log yet, and the
        // median still reads the quiet days.
        assert_eq!(burn(&samples, &[], now, bal), Some(3 * b));
        // With the upgrades logged, those days are left out altogether.
        let ups = [now - 6 * d + 1, now - 5 * d + 1, now - 4 * d + 1];
        assert_eq!(burn(&samples, &ups, now, bal), Some(3 * b));
        // A deploy today: today's stretch is left out, not read as burn.
        assert_eq!(burn(&samples, &[now - 1], now, bal - 50 * b), Some(3 * b));
        // A rise that lasts most of the week does show.
        let hot: Vec<_> = (0..7u64)
            .map(|i| (now - (7 - i) * d, 4 * t - i as u128 * 200 * b))
            .collect();
        assert_eq!(burn(&hot, &[], now, 4 * t - 7 * 200 * b), Some(200 * b));
        // Only upgrades in the window: no burn yet.
        assert_eq!(burn(&samples[6..], &[now - 1], now, bal), None);
    }

    #[test]
    fn upgrades_are_logged_and_kept_60_days() {
        let s = org();
        record_upgrade(&s.conn, NOW).unwrap();
        record_upgrade(&s.conn, NOW).unwrap();
        record_upgrade(&s.conn, NOW + 61 * DAY_NS).unwrap();
        assert_eq!(upgrades(&s.conn).unwrap(), vec![NOW + 61 * DAY_NS]);
    }

    #[test]
    fn hosting_health_uses_daily_samples() {
        let s = org();
        let t = 1_000_000_000_000u128;
        let now = NOW + 10 * DAY_NS;
        let at = |who: &str| Ctx {
            actor: who.into(),
            now_ns: now,
        };
        assert!(sample(&s.conn, now - 2 * DAY_NS, 3 * t).unwrap());
        assert!(
            !sample(&s.conn, now - 2 * DAY_NS + 1, 3 * t).unwrap(),
            "one a day"
        );
        sample(&s.conn, now - DAY_NS, 2 * t).unwrap();
        let m = Measured {
            cycles: t,
            stable_bytes: 1 << 20,
            heap_bytes: 1 << 20,
            database_bytes: 1 << 19,
        };
        let h = hosting(&s.conn, &at(ADMIN), m.clone()).unwrap();
        assert_eq!(h.burn_per_day, Some(t));
        assert_eq!(h.days_left, Some(1));
        assert_eq!(h.level, Level::Urgent);
        assert!(hosting(&s.conn, &at(STAFF), m).is_err());
    }
}
