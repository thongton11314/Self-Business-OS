//! Authenticator codes for high-risk actions (#288; decision 0003 #4).
//!
//! - Anyone can set up an authenticator app: the browser makes a 20-byte
//!   secret, shows it as a QR code, and sends it once with a first code. The
//!   secret is never returned.
//! - Per role, the owner or an admin requires codes. Turning a requirement on
//!   applies at once; turning it off waits 24 hours and emails the owner. Only
//!   the owner changes the Owner role's requirement.
//! - Someone whose roles require codes confirms a code before a high-risk
//!   action; a confirmed code covers 15 minutes. Codes are time-based (RFC
//!   6238: SHA-1, 30 seconds, 6 digits), one step of clock drift either side,
//!   and a code is never accepted twice.
//! - Five wrong codes in 15 minutes lock codes for 15 minutes and email the owner.
//! - The owner resets someone's codes (a lost phone); the person and the owner
//!   are emailed.

use crate::access::{self, cap, Role, HIGH_RISK_DELAY_NS};
use crate::{audit, CoreError, CoreResult, Ctx};
use hmac::{Hmac, Mac};
use rusqlite::{params, Connection, OptionalExtension};

/// How long a confirmed code covers high-risk actions.
pub const STEP_UP_NS: u64 = 15 * 60 * 1_000_000_000;
/// Wrong codes allowed in [`STEP_UP_NS`] before codes lock.
pub const MAX_FAILURES: i64 = 5;
/// Secret length in bytes (160 bits, RFC 4226's recommendation).
pub const SECRET_LEN: usize = 20;
const STEP_SECS: u64 = 30;

/// Start of the message a refused action carries, so the app can ask for a code.
pub const CODE_REQUIRED: &str = "code-required:";
/// Start of the message when codes are required but not set up yet.
pub const SETUP_REQUIRED: &str = "code-setup-required:";

/// The 6-digit code for `counter` (RFC 4226 HOTP with SHA-1).
pub fn hotp(secret: &[u8], counter: u64) -> u32 {
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret).expect("any key length");
    mac.update(&counter.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[19] & 0x0f) as usize;
    let bin = (u32::from(h[off]) & 0x7f) << 24
        | u32::from(h[off + 1]) << 16
        | u32::from(h[off + 2]) << 8
        | u32::from(h[off + 3]);
    bin % 1_000_000
}

fn step_of(now_ns: u64) -> u64 {
    now_ns / 1_000_000_000 / STEP_SECS
}

/// The step `code` matches near `now_ns` (one step either side), if any.
fn matching_step(secret: &[u8], code: &str, now_ns: u64) -> Option<u64> {
    let code = code.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let want: u32 = code.parse().ok()?;
    let now = step_of(now_ns);
    [now.saturating_sub(1), now, now + 1]
        .into_iter()
        .find(|s| hotp(secret, *s) == want)
}

/// Built-in roles that require codes now.
pub fn required_roles(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Role>> {
    let mut out = Vec::new();
    for r in Role::ALL {
        let on: Option<i64> = conn
            .query_row(
                "SELECT required FROM mfa_role_setting
                 WHERE role = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns <= ?2
                 ORDER BY effective_from_ns DESC, id DESC LIMIT 1",
                params![r.key(), now_ns as i64],
                |x| x.get(0),
            )
            .optional()?;
        if on == Some(1) {
            out.push(r);
        }
    }
    Ok(out)
}

/// A requirement change waiting its 24 hours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSetting {
    pub id: i64,
    pub role: Role,
    pub effective_from_ns: u64,
}

pub fn pending_settings(conn: &Connection, now_ns: u64) -> CoreResult<Vec<PendingSetting>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, role, effective_from_ns FROM mfa_role_setting
         WHERE cancelled_at_ns IS NULL AND effective_from_ns > ?1 ORDER BY effective_from_ns",
    )?;
    let rows = stmt
        .query_map([now_ns as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, role, from)| {
            Role::from_key(&role).map(|role| PendingSetting {
                id,
                role,
                effective_from_ns: from as u64,
            })
        })
        .collect())
}

fn require_manager(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    if crate::ops::has_owner_powers(conn, ctx)? {
        return Ok(true);
    }
    let root = crate::org::root(conn)?
        .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, root)?;
    Ok(false)
}

/// The roles that require codes now, and turn-offs waiting their 24 hours
/// (the owner and admins).
pub fn requirements(conn: &Connection, ctx: &Ctx) -> CoreResult<(Vec<Role>, Vec<PendingSetting>)> {
    require_manager(conn, ctx)?;
    Ok((
        required_roles(conn, ctx.now_ns)?,
        pending_settings(conn, ctx.now_ns)?,
    ))
}

/// Requires codes for a role, or stops requiring them (after 24 hours).
pub fn set_requirement(
    conn: &Connection,
    ctx: &Ctx,
    role: Role,
    required: bool,
) -> CoreResult<u64> {
    let by_owner = require_manager(conn, ctx)?;
    if role == Role::Owner && !by_owner {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin changes codes for the Owner role".into(),
        ));
    }
    let now_on = required_roles(conn, ctx.now_ns)?.contains(&role);
    let from = if !required && now_on {
        ctx.now_ns.saturating_add(HIGH_RISK_DELAY_NS)
    } else {
        ctx.now_ns
    };
    conn.execute(
        "UPDATE mfa_role_setting SET cancelled_at_ns = ?2, cancelled_by = ?3
         WHERE role = ?1 AND cancelled_at_ns IS NULL AND effective_from_ns > ?2",
        params![role.key(), ctx.now_ns as i64, ctx.actor],
    )?;
    conn.execute(
        "INSERT INTO mfa_role_setting (role, required, effective_from_ns, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![role.key(), i64::from(required), from as i64, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("mfa.require")
            .record(&format!("role:{}", role.key()))
            .before(format!("{}", u8::from(now_on)).as_bytes())
            .after(format!("{}", u8::from(required)).as_bytes()),
    )?;
    if !required && now_on {
        crate::email::notify_owner(
            conn,
            ctx,
            "Authenticator codes turned off",
            &format!(
                "{} stopped requiring authenticator codes for the {} role. It applies 24 hours \
                 after it was made; until then you can turn it back on in Admin, Operations.",
                ctx.actor,
                crate::invitations::role_label(role)
            ),
        )?;
    }
    Ok(from)
}

/// Does the caller need a confirmed code for high-risk actions? A Global
/// Admin holds the owner's powers, so they need one whenever the Owner role
/// does, even if the Global Admin role itself doesn't (0086).
fn needs_code(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    let required = required_roles(conn, ctx.now_ns)?;
    if required.is_empty() {
        return Ok(false);
    }
    let owner_needs = required.contains(&Role::Owner);
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| required.contains(&g.role) || (owner_needs && g.role == Role::Admin)))
}

/// What the caller's own codes look like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub enrolled: bool,
    pub required: bool,
    /// A confirmed code covers high-risk actions until then.
    pub confirmed_until_ns: Option<u64>,
    pub locked_until_ns: Option<u64>,
}

struct Row {
    secret: Vec<u8>,
    last_step: i64,
    failures: i64,
    failure_window_ns: i64,
    locked_until_ns: i64,
    step_up_until_ns: i64,
}

fn load(conn: &Connection, principal: &str) -> CoreResult<Option<Row>> {
    Ok(conn
        .query_row(
            "SELECT secret, last_step, failures, failure_window_ns, locked_until_ns, step_up_until_ns
             FROM mfa_secret WHERE principal = ?1",
            [principal],
            |r| {
                Ok(Row {
                    secret: r.get(0)?,
                    last_step: r.get(1)?,
                    failures: r.get(2)?,
                    failure_window_ns: r.get(3)?,
                    locked_until_ns: r.get(4)?,
                    step_up_until_ns: r.get(5)?,
                })
            },
        )
        .optional()?)
}

pub fn status(conn: &Connection, ctx: &Ctx) -> CoreResult<Status> {
    let row = load(conn, &ctx.actor)?;
    let now = ctx.now_ns as i64;
    Ok(Status {
        enrolled: row.is_some(),
        required: needs_code(conn, ctx)?,
        confirmed_until_ns: row
            .as_ref()
            .filter(|r| r.step_up_until_ns > now)
            .map(|r| r.step_up_until_ns as u64),
        locked_until_ns: row
            .as_ref()
            .filter(|r| r.locked_until_ns > now)
            .map(|r| r.locked_until_ns as u64),
    })
}

/// Sets up (or replaces) the caller's authenticator: `secret` from the browser
/// and the first code it shows.
pub fn enroll(conn: &Connection, ctx: &Ctx, secret: &[u8], code: &str) -> CoreResult<()> {
    if ctx.actor.is_empty() || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("sign in first".into()));
    }
    if secret.len() != SECRET_LEN {
        return Err(CoreError::Invalid(format!(
            "the authenticator secret must be {SECRET_LEN} bytes"
        )));
    }
    if let Some(r) = load(conn, &ctx.actor)? {
        // Replacing a working authenticator needs a code from it first.
        if r.step_up_until_ns <= ctx.now_ns as i64 {
            return Err(CoreError::Denied(format!(
                "{CODE_REQUIRED} confirm a code from your current authenticator first"
            )));
        }
    }
    let step = matching_step(secret, code, ctx.now_ns).ok_or_else(|| {
        CoreError::Invalid(
            "that code doesn't match; check the time on your phone and try again".into(),
        )
    })?;
    conn.execute(
        "INSERT INTO mfa_secret (principal, secret, last_step, failures, failure_window_ns,
             locked_until_ns, step_up_until_ns, created_at_ns)
         VALUES (?1, ?2, ?3, 0, 0, 0, ?4, ?5)
         ON CONFLICT (principal) DO UPDATE SET secret = excluded.secret,
             last_step = excluded.last_step, failures = 0, failure_window_ns = 0,
             locked_until_ns = 0, step_up_until_ns = excluded.step_up_until_ns,
             created_at_ns = excluded.created_at_ns",
        params![
            ctx.actor,
            secret,
            step as i64,
            ctx.now_ns.saturating_add(STEP_UP_NS) as i64,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(conn, ctx, &audit::Event::ok("mfa.enroll"))?;
    Ok(())
}

/// Checks a code; a right one covers high-risk actions for 15 minutes. Wrong
/// codes are counted and locked out after [`MAX_FAILURES`]. Returns `Ok(false)`
/// for a wrong code so the count is kept (the call still succeeds).
pub fn confirm(conn: &Connection, ctx: &Ctx, code: &str) -> CoreResult<bool> {
    let r = load(conn, &ctx.actor)?
        .ok_or_else(|| CoreError::Invalid("set up an authenticator app first".into()))?;
    let now = ctx.now_ns as i64;
    if r.locked_until_ns > now {
        return Err(CoreError::Denied(
            "too many wrong codes; try again in 15 minutes".into(),
        ));
    }
    match matching_step(&r.secret, code, ctx.now_ns).filter(|s| *s as i64 > r.last_step) {
        Some(step) => {
            conn.execute(
                "UPDATE mfa_secret SET last_step = ?2, failures = 0, failure_window_ns = 0,
                     step_up_until_ns = ?3 WHERE principal = ?1",
                params![
                    ctx.actor,
                    step as i64,
                    ctx.now_ns.saturating_add(STEP_UP_NS) as i64
                ],
            )?;
            audit::record(conn, ctx, &audit::Event::ok("mfa.confirm"))?;
            Ok(true)
        }
        None => {
            let fresh = now - r.failure_window_ns >= STEP_UP_NS as i64;
            let failures = if fresh { 1 } else { r.failures + 1 };
            let window = if fresh { now } else { r.failure_window_ns };
            let locked = failures >= MAX_FAILURES;
            conn.execute(
                "UPDATE mfa_secret SET failures = ?2, failure_window_ns = ?3, locked_until_ns = ?4
                 WHERE principal = ?1",
                params![
                    ctx.actor,
                    if locked { 0 } else { failures },
                    if locked { 0 } else { window },
                    if locked {
                        ctx.now_ns.saturating_add(STEP_UP_NS) as i64
                    } else {
                        r.locked_until_ns
                    }
                ],
            )?;
            audit::record(conn, ctx, &audit::Event::denied("mfa.fail"))?;
            if locked {
                crate::email::notify_owner(
                    conn,
                    ctx,
                    "Authenticator codes locked",
                    &format!(
                        "{} entered {MAX_FAILURES} wrong authenticator codes in 15 minutes, so \
                         their codes are locked for 15 minutes. If that wasn't them, check the \
                         audit trail.",
                        ctx.actor
                    ),
                )?;
            }
            Ok(false)
        }
    }
}

/// For the guard, before a high-risk action: refused unless the caller's roles
/// don't require codes or a confirmed code still covers them.
pub fn check_step_up(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    if !needs_code(conn, ctx)? {
        return Ok(());
    }
    match load(conn, &ctx.actor)? {
        None => Err(CoreError::Denied(format!(
            "{SETUP_REQUIRED} your role needs an authenticator app for this; set it up on Me"
        ))),
        Some(r) if r.step_up_until_ns > ctx.now_ns as i64 => Ok(()),
        Some(_) => Err(CoreError::Denied(format!(
            "{CODE_REQUIRED} enter the code from your authenticator app"
        ))),
    }
}

/// The owner or a Global Admin clears someone's authenticator (a lost phone).
/// They set it up again.
pub fn reset(conn: &Connection, ctx: &Ctx, principal: &str) -> CoreResult<()> {
    if !crate::ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin resets authenticator codes".into(),
        ));
    }
    if principal == ctx.actor {
        return Err(CoreError::Denied(
            "you can't reset your own codes; set up a new authenticator on Me".into(),
        ));
    }
    clear(conn, ctx, principal)
}

/// The same reset with the controller key, for a sole owner who lost their
/// phone (hosting runbook, "Locked out of authenticator codes").
pub fn reset_by_controller(conn: &Connection, ctx: &Ctx, principal: &str) -> CoreResult<()> {
    clear(conn, ctx, principal)
}

fn clear(conn: &Connection, ctx: &Ctx, principal: &str) -> CoreResult<()> {
    let n = conn.execute("DELETE FROM mfa_secret WHERE principal = ?1", [principal])?;
    if n == 0 {
        return Err(CoreError::NotFound(
            "that person has no authenticator set up".into(),
        ));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("mfa.reset").record(&format!("principal:{principal}")),
    )?;
    let who: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT display_name, work_email FROM person WHERE principal = ?1 LIMIT 1",
            [principal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let name = who.as_ref().map_or(principal, |w| w.0.as_str()).to_string();
    crate::email::notify_owner(
        conn,
        ctx,
        "Authenticator codes reset",
        &format!(
            "{}'s authenticator codes were reset. They set up a new app on Me.",
            name
        ),
    )?;
    if let Some((_, Some(to))) = who {
        crate::email::enqueue(
            conn,
            ctx,
            "mfa_reset",
            &to,
            "Your authenticator codes were reset",
            "The owner reset your authenticator codes. Set up your authenticator app again on \
             Me in Business OS. If you didn't ask for this, tell the owner.",
            None,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, ADMIN, HR, MANAGER, OWNER};

    /// RFC 6238 appendix B, SHA-1: the secret "12345678901234567890".
    #[test]
    fn rfc_6238_vectors() {
        let k = b"12345678901234567890";
        for (secs, code) in [
            (59u64, 94_287_082u32),
            (1_111_111_109, 7_081_804),
            (1_111_111_111, 14_050_471),
            (1_234_567_890, 89_005_924),
            (2_000_000_000, 69_279_037),
        ] {
            assert_eq!(hotp(k, secs / 30), code % 1_000_000, "{secs}");
        }
    }

    const SECRET: [u8; 20] = [7; 20];
    const T0: u64 = 1_800_000_000_000_000_000;

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }
    fn code(now: u64) -> String {
        format!("{:06}", hotp(&SECRET, step_of(now)))
    }

    #[test]
    fn a_global_admin_needs_a_code_whenever_the_owner_does() {
        // 0088: Global Admin holds the owner's money powers, so the Owner
        // role's code requirement covers them too.
        let s = sample();
        let c = &s.conn;
        check_step_up(c, &at(ADMIN, T0)).unwrap();
        set_requirement(c, &at(OWNER, T0), Role::Owner, true).unwrap();
        assert!(!required_roles(c, T0).unwrap().contains(&Role::Admin));
        assert!(
            matches!(check_step_up(c, &at(ADMIN, T0)), Err(CoreError::Denied(m)) if m.starts_with(SETUP_REQUIRED))
        );
        enroll(c, &at(ADMIN, T0), &SECRET, &code(T0)).unwrap();
        check_step_up(c, &at(ADMIN, T0 + 1)).unwrap();
        let later = T0 + STEP_UP_NS + 1;
        assert!(
            matches!(check_step_up(c, &at(ADMIN, later)), Err(CoreError::Denied(m)) if m.starts_with(CODE_REQUIRED))
        );
        // Others are unaffected.
        check_step_up(c, &at(HR, later)).unwrap();
    }

    #[test]
    fn required_roles_need_a_fresh_code_and_codes_are_single_use() {
        let s = sample();
        let c = &s.conn;
        // Nothing required: high-risk actions go through.
        check_step_up(c, &at(HR, T0)).unwrap();
        // HR requires codes (an admin turns it on at once).
        set_requirement(c, &at(ADMIN, T0), Role::HrManager, true).unwrap();
        assert!(
            matches!(check_step_up(c, &at(HR, T0)), Err(CoreError::Denied(m)) if m.starts_with(SETUP_REQUIRED))
        );
        check_step_up(c, &at(MANAGER, T0)).unwrap();
        // Setting up needs a right first code, and covers 15 minutes.
        assert!(enroll(c, &at(HR, T0), &SECRET, "000000").is_err() || code(T0) == "000000");
        enroll(c, &at(HR, T0), &SECRET, &code(T0)).unwrap();
        check_step_up(c, &at(HR, T0 + 1)).unwrap();
        let later = T0 + STEP_UP_NS + 1;
        assert!(
            matches!(check_step_up(c, &at(HR, later)), Err(CoreError::Denied(m)) if m.starts_with(CODE_REQUIRED))
        );
        // A used code can't be used again; a new one works.
        assert!(!confirm(c, &at(HR, later), &code(T0)).unwrap());
        assert!(confirm(c, &at(HR, later), &code(later)).unwrap());
        assert!(
            !confirm(c, &at(HR, later + 1), &code(later)).unwrap(),
            "no reuse"
        );
        check_step_up(c, &at(HR, later + 2)).unwrap();
        // One step of drift is fine.
        let t = later + 10 * 60 * 1_000_000_000;
        assert!(confirm(c, &at(HR, t), &code(t + 30_000_000_000)).unwrap());
        assert!(status(c, &at(HR, t)).unwrap().enrolled);
    }

    #[test]
    fn wrong_codes_lock_and_the_owner_hears() {
        let s = sample();
        let c = &s.conn;
        c.execute(
            "INSERT INTO notify_setting (key, value) VALUES ('owner_email', 'owner@example.com')",
            [],
        )
        .unwrap();
        enroll(c, &at(HR, T0), &SECRET, &code(T0)).unwrap();
        let t = T0 + 120_000_000_000;
        let wrong = if code(t) == "123456" {
            "654321"
        } else {
            "123456"
        };
        for i in 0..MAX_FAILURES {
            assert!(!confirm(c, &at(HR, t + i as u64), wrong).unwrap());
        }
        assert!(matches!(
            confirm(c, &at(HR, t + 10), &code(t)),
            Err(CoreError::Denied(_))
        ));
        let mails: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM email_outbox WHERE subject = 'Authenticator codes locked'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mails, 1);
        let after = t + STEP_UP_NS + 60_000_000_000;
        assert!(confirm(c, &at(HR, after), &code(after)).unwrap());
    }

    #[test]
    fn turning_codes_off_waits_a_day_and_only_the_owner_resets() {
        let s = sample();
        let c = &s.conn;
        // A Global Admin may change the Owner role's codes, like the owner (0088).
        set_requirement(c, &at(ADMIN, T0), Role::Owner, true).unwrap();
        assert!(matches!(
            set_requirement(c, &at(HR, T0), Role::Staff, true),
            Err(CoreError::Denied(_))
        ));
        set_requirement(c, &at(OWNER, T0), Role::Admin, true).unwrap();
        let from = set_requirement(c, &at(ADMIN, T0 + 5), Role::Admin, false).unwrap();
        assert_eq!(from, T0 + 5 + HIGH_RISK_DELAY_NS);
        assert!(required_roles(c, T0 + 6).unwrap().contains(&Role::Admin));
        assert_eq!(pending_settings(c, T0 + 6).unwrap().len(), 1);
        assert!(!required_roles(c, from).unwrap().contains(&Role::Admin));

        enroll(c, &at(HR, T0), &SECRET, &code(T0)).unwrap();
        assert!(matches!(
            reset(c, &at(MANAGER, T0), HR),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            reset(c, &at(OWNER, T0), OWNER),
            Err(CoreError::Denied(_))
        ));
        reset(c, &at(OWNER, T0), HR).unwrap();
        assert!(!status(c, &at(HR, T0)).unwrap().enrolled);
        // Replacing a working authenticator needs a fresh code from it.
        enroll(c, &at(HR, T0), &SECRET, &code(T0)).unwrap();
        let later = T0 + STEP_UP_NS + 1;
        assert!(matches!(
            enroll(c, &at(HR, later), &[9; 20], "000000"),
            Err(CoreError::Denied(m)) if m.starts_with(CODE_REQUIRED)
        ));
    }
}
