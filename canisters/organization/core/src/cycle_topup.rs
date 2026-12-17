//! Automatic cycle top-up (#331; board 41, decision 0039).
//!
//! The organization canister's own ICP account (its principal, default
//! subaccount) is funded only by the owner, from their wallet. When the
//! owner turns top-up on, the hourly timer checks days left; below the
//! owner's threshold it pays the owner's per-top-up amount to the cycles
//! minting canister for this canister's cycles, never past the owner's
//! monthly limit. The canister code can pay no one else.
//!
//! - Off by default. Only the owner reads or changes the settings, and a change
//!   needs an authenticator code confirmed in the last 15 minutes (the app's
//!   step-up, #288), whatever the role's requirement. Every change is audited
//!   and emailed to the owner.
//! - The plan ([`plan`]) is pure: the canister reads days left and the
//!   account's balance, asks for the plan, makes the calls and records each
//!   step here.
//! - A transfer is recorded as `pending` with its block before the notify; a
//!   failed notify is retried on the next run with the same block, so ICP is
//!   never lost and never paid twice.
//! - Skips (limit reached, account too low) are recorded once a day; every
//!   top-up, skip and failure emails the owner.

use rusqlite::{Connection, OptionalExtension};

use crate::{audit, email, localtime, mfa, ops, CoreError, CoreResult, Ctx};

/// The ICP ledger's transfer fee, in e8s.
pub const FEE_E8S: u64 = 10_000;
/// 1 ICP in e8s.
pub const ICP: u64 = 100_000_000;
const DAY_NS: u64 = 24 * 3600 * 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// Top up when days left fall below this.
    pub threshold_days: u32,
    pub amount_e8s: u64,
    pub monthly_limit_e8s: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            threshold_days: 60,
            amount_e8s: ICP / 2,
            monthly_limit_e8s: ICP,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Pending,
    Done,
    Skip,
    Fail,
}

impl EventKind {
    fn key(self) -> &'static str {
        match self {
            EventKind::Pending => "pending",
            EventKind::Done => "done",
            EventKind::Skip => "skip",
            EventKind::Fail => "fail",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "pending" => EventKind::Pending,
            "done" => EventKind::Done,
            "skip" => EventKind::Skip,
            _ => EventKind::Fail,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at_ns: u64,
    pub kind: EventKind,
    pub amount_e8s: u64,
    pub block_index: Option<u64>,
    pub cycles: Option<u128>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    pub settings: Settings,
    /// Paid (or pending) this month.
    pub spent_this_month_e8s: u64,
    /// The last 20 events, newest first.
    pub history: Vec<Event>,
}

/// What the timer should do now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Top-up is off, or days left are fine (or unknown).
    Nothing,
    /// Retry the notify for a transfer already made.
    Notify { block_index: u64, amount_e8s: u64 },
    /// Pay this amount to the cycles minting canister.
    TopUp { amount_e8s: u64 },
    /// Don't pay; record why (once a day).
    Skip { reason: String },
}

fn month_of(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    let tz = crate::home::org_time_zone(conn)?;
    Ok(localtime::local_date(now_ns, &tz)[..7].to_string())
}

pub fn load(conn: &Connection) -> CoreResult<Settings> {
    Ok(conn
        .query_row(
            "SELECT enabled, threshold_days, amount_e8s, monthly_limit_e8s FROM topup_setting WHERE id = 1",
            [],
            |r| {
                Ok(Settings {
                    enabled: r.get::<_, i64>(0)? != 0,
                    threshold_days: r.get::<_, i64>(1)? as u32,
                    amount_e8s: r.get::<_, i64>(2)? as u64,
                    monthly_limit_e8s: r.get::<_, i64>(3)? as u64,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn spent(conn: &Connection, month: &str) -> CoreResult<u64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(amount_e8s), 0) FROM topup_event WHERE month = ?1 AND kind IN ('pending', 'done')",
        [month],
        |r| r.get::<_, i64>(0),
    )? as u64)
}

fn owner_only(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    if !ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin sees and changes automatic top-up".into(),
        ));
    }
    Ok(())
}

/// The settings, this month's spend and the history. The owner only.
pub fn overview(conn: &Connection, ctx: &Ctx) -> CoreResult<Overview> {
    owner_only(conn, ctx)?;
    let mut stmt = conn.prepare_cached(
        "SELECT at_ns, kind, amount_e8s, block_index, cycles, reason FROM topup_event ORDER BY id DESC LIMIT 20",
    )?;
    let history = stmt
        .query_map([], |r| {
            Ok(Event {
                at_ns: r.get::<_, i64>(0)? as u64,
                kind: EventKind::from_key(&r.get::<_, String>(1)?),
                amount_e8s: r.get::<_, i64>(2)? as u64,
                block_index: r.get::<_, Option<i64>>(3)?.map(|b| b as u64),
                cycles: r.get::<_, Option<i64>>(4)?.map(|c| c as u128),
                reason: r.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Overview {
        settings: load(conn)?,
        spent_this_month_e8s: spent(conn, &month_of(conn, ctx.now_ns)?)?,
        history,
    })
}

fn e8s(v: u64) -> String {
    format!("{}.{:02} ICP", v / ICP, (v % ICP) / (ICP / 100))
}

/// Saves the settings. The owner only, with a code confirmed in the last 15
/// minutes; audited and emailed to the owner.
pub fn save(conn: &Connection, ctx: &Ctx, s: &Settings) -> CoreResult<()> {
    owner_only(conn, ctx)?;
    let st = mfa::status(conn, ctx)?;
    if !st.enrolled {
        return Err(CoreError::Denied(format!(
            "{} automatic top-up needs an authenticator app; set it up on Me",
            mfa::SETUP_REQUIRED
        )));
    }
    if st.confirmed_until_ns.is_none() {
        return Err(CoreError::Denied(format!(
            "{} enter the code from your authenticator app",
            mfa::CODE_REQUIRED
        )));
    }
    if !(7..=365).contains(&s.threshold_days) {
        return Err(CoreError::Invalid(
            "the threshold is 7 to 365 days left".into(),
        ));
    }
    if !(ICP / 10..=100 * ICP).contains(&s.amount_e8s) {
        return Err(CoreError::Invalid("each top-up is 0.10 to 100 ICP".into()));
    }
    if s.monthly_limit_e8s < s.amount_e8s || s.monthly_limit_e8s > 1_000 * ICP {
        return Err(CoreError::Invalid(
            "the monthly limit is at least one top-up and at most 1,000 ICP".into(),
        ));
    }
    let before = load(conn)?;
    conn.execute(
        "INSERT INTO topup_setting (id, enabled, threshold_days, amount_e8s, monthly_limit_e8s, updated_by, updated_at_ns)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (id) DO UPDATE SET enabled = excluded.enabled, threshold_days = excluded.threshold_days,
             amount_e8s = excluded.amount_e8s, monthly_limit_e8s = excluded.monthly_limit_e8s,
             updated_by = excluded.updated_by, updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![
            s.enabled as i64,
            s.threshold_days,
            s.amount_e8s as i64,
            s.monthly_limit_e8s as i64,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let summary = format!(
        "{}; below {} days left; {} each; at most {} a month",
        if s.enabled { "on" } else { "off" },
        s.threshold_days,
        e8s(s.amount_e8s),
        e8s(s.monthly_limit_e8s)
    );
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("topup.settings")
            .before(format!("{before:?}").as_bytes())
            .after(summary.as_bytes()),
    )?;
    email::notify_owner(
        conn,
        ctx,
        "Automatic cycle top-up changed",
        &format!("Automatic cycle top-up is now {summary}."),
    )?;
    Ok(())
}

/// What to do now, given days left and the account's balance.
pub fn plan(
    conn: &Connection,
    now_ns: u64,
    days_left: Option<u64>,
    balance_e8s: u64,
) -> CoreResult<Plan> {
    let s = load(conn)?;
    if !s.enabled {
        return Ok(Plan::Nothing);
    }
    // A transfer whose notify never landed comes first.
    let pending: Option<(i64, i64)> = conn
        .query_row(
            "SELECT block_index, amount_e8s FROM topup_event WHERE kind = 'pending' ORDER BY id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((b, a)) = pending {
        return Ok(Plan::Notify {
            block_index: b as u64,
            amount_e8s: a as u64,
        });
    }
    match days_left {
        Some(d) if d < s.threshold_days as u64 => {}
        _ => return Ok(Plan::Nothing),
    }
    let month = month_of(conn, now_ns)?;
    if spent(conn, &month)? + s.amount_e8s > s.monthly_limit_e8s {
        return Ok(Plan::Skip {
            reason: "monthly limit reached".into(),
        });
    }
    if balance_e8s < s.amount_e8s + FEE_E8S {
        return Ok(Plan::Skip {
            reason: format!("top-up account has {}, below one top-up", e8s(balance_e8s)),
        });
    }
    Ok(Plan::TopUp {
        amount_e8s: s.amount_e8s,
    })
}

fn event(
    conn: &Connection,
    now_ns: u64,
    kind: EventKind,
    amount: u64,
    block: Option<u64>,
    reason: &str,
) -> CoreResult<i64> {
    conn.execute(
        "INSERT INTO topup_event (at_ns, kind, month, amount_e8s, block_index, reason) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            now_ns as i64,
            kind.key(),
            month_of(conn, now_ns)?,
            amount as i64,
            block.map(|b| b as i64),
            reason
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn system(now_ns: u64) -> Ctx {
    Ctx {
        actor: audit::SYSTEM_ACTOR.to_string(),
        now_ns,
    }
}

fn tell(
    conn: &Connection,
    now_ns: u64,
    subject: &str,
    text: &str,
    action: &str,
    detail: &str,
) -> CoreResult<()> {
    let ctx = system(now_ns);
    audit::record(
        conn,
        &ctx,
        &audit::Event::ok(action).after(detail.as_bytes()),
    )?;
    email::notify_owner(conn, &ctx, subject, text)?;
    Ok(())
}

/// Records a skip, at most once a day for the same reason.
pub fn record_skip(conn: &Connection, now_ns: u64, reason: &str) -> CoreResult<bool> {
    let recent: Option<i64> = conn
        .query_row(
            "SELECT id FROM topup_event WHERE kind = 'skip' AND reason = ?1 AND at_ns > ?2",
            rusqlite::params![reason, now_ns.saturating_sub(DAY_NS) as i64],
            |r| r.get(0),
        )
        .optional()?;
    if recent.is_some() {
        return Ok(false);
    }
    event(conn, now_ns, EventKind::Skip, 0, None, reason)?;
    tell(
        conn,
        now_ns,
        "Automatic cycle top-up skipped",
        &format!("Days left are below your threshold, but no top-up was made: {reason}."),
        "topup.skip",
        reason,
    )?;
    Ok(true)
}

/// Records a transfer the ledger accepted, before the notify.
pub fn record_transfer(
    conn: &Connection,
    now_ns: u64,
    amount_e8s: u64,
    block_index: u64,
) -> CoreResult<()> {
    event(
        conn,
        now_ns,
        EventKind::Pending,
        amount_e8s,
        Some(block_index),
        "",
    )?;
    audit::record(
        conn,
        &system(now_ns),
        &audit::Event::ok("topup.transfer")
            .after(format!("{amount_e8s} e8s, block {block_index}").as_bytes()),
    )?;
    Ok(())
}

/// Records the cycles minted for a transfer: the top-up is done.
pub fn record_done(
    conn: &Connection,
    now_ns: u64,
    block_index: u64,
    cycles: u128,
) -> CoreResult<()> {
    let amount: i64 = conn
        .query_row(
            "SELECT amount_e8s FROM topup_event WHERE kind = 'pending' AND block_index = ?1",
            [block_index as i64],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("pending top-up block {block_index}")))?;
    conn.execute(
        "UPDATE topup_event SET kind = 'done', cycles = ?2 WHERE kind = 'pending' AND block_index = ?1",
        rusqlite::params![block_index as i64, cycles.min(i64::MAX as u128) as i64],
    )?;
    let t = cycles as f64 / 1e12;
    tell(
        conn,
        now_ns,
        "Automatic cycle top-up made",
        &format!(
            "{} became {t:.2} trillion cycles for Business OS (ledger block {block_index}).",
            e8s(amount as u64)
        ),
        "topup.run",
        &format!("{amount} e8s, block {block_index}, {cycles} cycles"),
    )
}

/// Records a failure. A failed notify leaves the transfer pending, so it is
/// retried; a failed transfer moved no ICP.
pub fn record_failure(
    conn: &Connection,
    now_ns: u64,
    stage: &str,
    message: &str,
) -> CoreResult<()> {
    let message: String = message.chars().take(300).collect();
    event(
        conn,
        now_ns,
        EventKind::Fail,
        0,
        None,
        &format!("{stage}: {message}"),
    )?;
    tell(
        conn,
        now_ns,
        "Automatic cycle top-up failed",
        &format!(
            "The {stage} step failed: {message}. {}",
            if stage == "notify" {
                "The ICP was sent; the app will finish the top-up on its next try."
            } else {
                "No ICP was sent."
            }
        ),
        "topup.fail",
        &format!("{stage}: {message}"),
    )
}

/// Closes a pending transfer the cycles minting canister won't finish (it
/// refunded the ICP, less fees, to the top-up account), so it isn't retried.
pub fn close_pending(
    conn: &Connection,
    now_ns: u64,
    block_index: u64,
    reason: &str,
) -> CoreResult<()> {
    conn.execute(
        "UPDATE topup_event SET kind = 'fail', reason = ?2 WHERE kind = 'pending' AND block_index = ?1",
        rusqlite::params![block_index as i64, format!("refunded: {}", reason.chars().take(200).collect::<String>())],
    )?;
    tell(
        conn,
        now_ns,
        "Automatic cycle top-up refunded",
        &format!("The cycles minting canister didn't use ledger block {block_index} and refunds it to the top-up account: {reason}."),
        "topup.fail",
        &format!("refunded block {block_index}: {reason}"),
    )
}

/// The 32-byte subaccount of the cycles minting canister for a canister's
/// top-up: the principal's length, then its bytes, zero padded.
pub fn cmc_subaccount(canister: &[u8]) -> [u8; 32] {
    let mut s = [0u8; 32];
    let n = canister.len().min(31);
    s[0] = n as u8;
    s[1..=n].copy_from_slice(&canister[..n]);
    s
}

/// The top-up memo the cycles minting canister expects: "TPUP" as a
/// little-endian 64-bit number (1347768404).
pub const TOPUP_MEMO: u64 = 0x5055_5054;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ADMIN, MANAGER, OWNER};

    /// 2026-12-11, noon-ish UTC.
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(who: &str) -> Ctx {
        Ctx {
            now_ns: NOW,
            ..ctx(who)
        }
    }

    fn confirm_code(s: &Sample, who: &str) {
        let secret = [7u8; mfa::SECRET_LEN];
        let code = |t: u64| format!("{:06}", mfa::hotp(&secret, t / 1_000_000_000 / 30));
        mfa::enroll(&s.conn, &at(who), &secret, &code(NOW)).unwrap();
        // Enrolling confirms nothing; a fresh code (next step) does.
        let later = Ctx {
            now_ns: NOW + 31_000_000_000,
            ..ctx(who)
        };
        assert!(mfa::confirm(&s.conn, &later, &code(later.now_ns)).unwrap());
    }

    fn on(s: &Sample) {
        confirm_code(s, OWNER);
        save(
            &s.conn,
            &Ctx {
                now_ns: NOW + 32_000_000_000,
                ..ctx(OWNER)
            },
            &Settings {
                enabled: true,
                threshold_days: 60,
                amount_e8s: ICP / 2,
                monthly_limit_e8s: ICP,
            },
        )
        .unwrap();
    }

    #[test]
    fn off_by_default_and_nothing_is_spent() {
        let s = sample();
        assert!(!load(&s.conn).unwrap().enabled);
        assert_eq!(
            plan(&s.conn, NOW, Some(3), 100 * ICP).unwrap(),
            Plan::Nothing
        );
    }

    #[test]
    fn only_the_owner_with_a_fresh_code_changes_it() {
        let s = sample();
        let settings = Settings {
            enabled: true,
            ..Settings::default()
        };
        assert!(matches!(
            save(&s.conn, &at(MANAGER), &settings),
            Err(CoreError::Denied(_))
        ));
        assert!(overview(&s.conn, &at(MANAGER)).is_err());
        // A Global Admin may, with a code like the owner (0088).
        let e = save(&s.conn, &at(ADMIN), &settings).unwrap_err();
        assert!(e.to_string().contains(mfa::SETUP_REQUIRED), "{e}");
        let e = save(&s.conn, &at(OWNER), &settings).unwrap_err();
        assert!(e.to_string().contains(mfa::SETUP_REQUIRED), "{e}");
        on(&s);
        assert!(load(&s.conn).unwrap().enabled);
        // An hour later the code no longer covers a change.
        let late = Ctx {
            now_ns: NOW + 3_600_000_000_000,
            ..ctx(OWNER)
        };
        let e = save(&s.conn, &late, &settings).unwrap_err();
        assert!(e.to_string().contains(mfa::CODE_REQUIRED), "{e}");
    }

    #[test]
    fn limits_are_checked() {
        let s = sample();
        confirm_code(&s, OWNER);
        let c = Ctx {
            now_ns: NOW + 32_000_000_000,
            ..ctx(OWNER)
        };
        let bad = |t: u32, a: u64, m: u64| {
            save(
                &s.conn,
                &c,
                &Settings {
                    enabled: true,
                    threshold_days: t,
                    amount_e8s: a,
                    monthly_limit_e8s: m,
                },
            )
            .is_err()
        };
        assert!(bad(3, ICP, ICP));
        assert!(bad(60, ICP / 100, ICP));
        assert!(bad(60, ICP, ICP / 2));
        assert!(bad(60, ICP, 2_000 * ICP));
        assert!(!bad(60, ICP, 2 * ICP));
    }

    #[test]
    fn tops_up_below_the_threshold_within_the_monthly_limit() {
        let s = sample();
        on(&s);
        assert_eq!(
            plan(&s.conn, NOW, Some(90), 10 * ICP).unwrap(),
            Plan::Nothing
        );
        assert_eq!(plan(&s.conn, NOW, None, 10 * ICP).unwrap(), Plan::Nothing);
        assert_eq!(
            plan(&s.conn, NOW, Some(59), 10 * ICP).unwrap(),
            Plan::TopUp {
                amount_e8s: ICP / 2
            }
        );
        record_transfer(&s.conn, NOW, ICP / 2, 41).unwrap();
        // The notify didn't land yet: retry it, don't pay again.
        assert_eq!(
            plan(&s.conn, NOW, Some(59), 10 * ICP).unwrap(),
            Plan::Notify {
                block_index: 41,
                amount_e8s: ICP / 2
            }
        );
        record_done(&s.conn, NOW, 41, 1_620_000_000_000).unwrap();
        // A second half ICP fits the 1 ICP month; a third doesn't.
        assert_eq!(
            plan(&s.conn, NOW, Some(59), 10 * ICP).unwrap(),
            Plan::TopUp {
                amount_e8s: ICP / 2
            }
        );
        record_transfer(&s.conn, NOW, ICP / 2, 42).unwrap();
        record_done(&s.conn, NOW, 42, 1_620_000_000_000).unwrap();
        assert_eq!(
            plan(&s.conn, NOW, Some(59), 10 * ICP).unwrap(),
            Plan::Skip {
                reason: "monthly limit reached".into()
            }
        );
        // Next month starts again.
        let next = NOW + 31 * DAY_NS;
        assert_eq!(
            plan(&s.conn, next, Some(59), 10 * ICP).unwrap(),
            Plan::TopUp {
                amount_e8s: ICP / 2
            }
        );
        let o = overview(&s.conn, &at(OWNER)).unwrap();
        assert_eq!(o.spent_this_month_e8s, ICP);
        assert_eq!(o.history.len(), 2);
        assert_eq!(o.history[0].cycles, Some(1_620_000_000_000));
    }

    #[test]
    fn a_low_account_is_skipped_and_skips_are_recorded_once_a_day() {
        let s = sample();
        on(&s);
        let p = plan(&s.conn, NOW, Some(10), ICP / 2).unwrap();
        let Plan::Skip { reason } = p else {
            panic!("{p:?}")
        };
        assert!(reason.contains("0.50 ICP"), "{reason}");
        assert!(record_skip(&s.conn, NOW, &reason).unwrap());
        assert!(!record_skip(&s.conn, NOW + 3_600_000_000_000, &reason).unwrap());
        assert!(record_skip(&s.conn, NOW + DAY_NS + 1, &reason).unwrap());
    }

    #[test]
    fn a_failure_is_recorded_and_a_failed_notify_stays_pending() {
        let s = sample();
        on(&s);
        record_transfer(&s.conn, NOW, ICP / 2, 7).unwrap();
        record_failure(&s.conn, NOW, "notify", "Processing").unwrap();
        assert_eq!(
            plan(&s.conn, NOW, Some(10), 0).unwrap(),
            Plan::Notify {
                block_index: 7,
                amount_e8s: ICP / 2
            }
        );
        let h = overview(&s.conn, &at(OWNER)).unwrap().history;
        assert_eq!(h[0].kind, EventKind::Fail);
        assert!(h[0].reason.starts_with("notify: Processing"));
        // A refund closes it: no more retries, and it doesn't count as spent.
        close_pending(&s.conn, NOW, 7, "bad memo").unwrap();
        assert_eq!(
            plan(&s.conn, NOW, Some(10), 10 * ICP).unwrap(),
            Plan::TopUp {
                amount_e8s: ICP / 2
            }
        );
        assert_eq!(
            overview(&s.conn, &at(OWNER)).unwrap().spent_this_month_e8s,
            0
        );
    }

    #[test]
    fn the_cmc_subaccount_and_memo_match_the_spec() {
        let sub = cmc_subaccount(&[1, 2, 3]);
        assert_eq!(&sub[..4], &[3, 1, 2, 3]);
        assert!(sub[4..].iter().all(|b| *b == 0));
        assert_eq!(TOPUP_MEMO, 1_347_768_404);
        assert_eq!(&TOPUP_MEMO.to_le_bytes()[..4], b"TPUP");
    }
}
