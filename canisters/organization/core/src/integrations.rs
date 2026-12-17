//! Outside-service connections: the Integrations page (#70; decision 0020 #4,
//! design "Threats" #5, 0003 #9 and #15).
//!
//! Admins and the owner paste a key once. It is stored here and only ever read by
//! [`secret_for`], which the canister uses to make the outcall; no method returns
//! it and no log or audit event contains it (audit events hold digests of the
//! service, last four characters and sender only). Every connect, test and
//! disconnect is audited and emails the owner. Bank and payroll connections wait
//! 24 hours before they start, so the owner can cancel (by disconnecting).

use crate::access::{authorize, cap};
use crate::{audit, email, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// How long a high-risk connection waits before it starts (0003 #9).
pub const HIGH_RISK_DELAY_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

/// A service that can be connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    pub key: &'static str,
    pub name: &'static str,
    /// Needs a sender address (email services).
    pub needs_sender: bool,
    /// Waits 24 hours before starting (banks, payroll).
    pub delayed: bool,
}

pub const RESEND: Service = Service {
    key: "resend",
    name: "Email (Resend)",
    needs_sender: true,
    delayed: false,
};

/// Square, read-only (#90): sales, refunds, tips and card fees. A personal
/// access token from the Square developer dashboard with ORDERS_READ,
/// MERCHANT_PROFILE_READ and CUSTOMERS_READ. Read-only, so no 24-hour wait.
pub const SQUARE: Service = Service {
    key: "square",
    name: "Square",
    needs_sender: false,
    delayed: false,
};

/// Square's sandbox, for trying the connection with test data. Used only while
/// the live Square card isn't connected.
pub const SQUARE_SANDBOX: Service = Service {
    key: "square-sandbox",
    name: "Square sandbox (test data)",
    needs_sender: false,
    delayed: false,
};

/// SimpleFIN Bridge bank feeds (#88). The owner pastes the one-time setup token;
/// the canister claims it at once and keeps only the access address. Bank
/// connections wait 24 hours before they read (0003 #9).
pub const SIMPLEFIN: Service = Service {
    key: "simplefin",
    name: "Bank feeds (SimpleFIN)",
    needs_sender: false,
    delayed: true,
};

/// Plaid bank feeds (#88; decision 0020 #2), alongside SimpleFIN: the client id
/// and secret from the Plaid dashboard, pasted as `client_id:secret`. The live key
/// (Plaid's free Trial, then Production) waits 24 hours like any bank connection;
/// each bank signed in through Plaid Link waits again.
pub const PLAID: Service = Service {
    key: "plaid",
    name: "Bank feeds (Plaid)",
    needs_sender: false,
    delayed: true,
};

/// Plaid's sandbox, for trying the connection with test banks. Used only while
/// the live Plaid card isn't connected.
pub const PLAID_SANDBOX: Service = Service {
    key: "plaid-sandbox",
    name: "Plaid sandbox (test banks)",
    needs_sender: false,
    delayed: false,
};

/// Google Maps (#102; decision 0020 #3): a browser key limited to the app's
/// addresses and to Maps JavaScript, Places and Geocoding. Unlike the other
/// keys it is handed to signed-in people who can see the locations map, since
/// the browser loads the map with it; Google's address limits protect it.
pub const GOOGLE_MAPS: Service = Service {
    key: "google-maps",
    name: "Google Maps (browser key)",
    needs_sender: false,
    delayed: false,
};

/// Anthropic's API, for Ask Business OS (#105). An API key from the Claude
/// Console. Ask stays paused until the owner also sets a monthly spend limit.
pub const ANTHROPIC: Service = Service {
    key: "anthropic",
    name: "Anthropic (Ask Business OS)",
    needs_sender: false,
    delayed: false,
};

pub const SERVICES: &[Service] = &[
    RESEND,
    SQUARE,
    SQUARE_SANDBOX,
    SIMPLEFIN,
    PLAID,
    PLAID_SANDBOX,
    GOOGLE_MAPS,
    ANTHROPIC,
];

/// A bank-like service used only by tests of the 24-hour wait.
#[cfg(test)]
const TEST_BANK: Service = Service {
    key: "test-bank",
    name: "Test bank",
    needs_sender: false,
    delayed: true,
};

fn service(key: &str) -> CoreResult<Service> {
    #[cfg(test)]
    if key == TEST_BANK.key {
        return Ok(TEST_BANK);
    }
    SERVICES
        .iter()
        .copied()
        .find(|s| s.key == key)
        .ok_or_else(|| CoreError::Invalid(format!("unknown service '{key}'")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Saved, not tested yet.
    Untested,
    Ok,
    Error,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Untested => "untested",
            Status::Ok => "ok",
            Status::Error => "error",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "ok" => Status::Ok,
            "error" => Status::Error,
            _ => Status::Untested,
        }
    }
}

/// What a card shows. Never the key: only its last four characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub service: &'static str,
    pub name: &'static str,
    pub needs_sender: bool,
    pub connected: bool,
    pub key_last4: Option<String>,
    pub sender: Option<String>,
    pub status: Option<Status>,
    pub status_detail: Option<String>,
    pub last_test_ns: Option<u64>,
    /// When a waiting connection starts; `None` once it has started.
    pub starts_at_ns: Option<u64>,
}

/// The owner's alert address and email counts, for the email card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmailSummary {
    pub owner_alert_address: Option<String>,
    pub queued: u64,
    pub failed: u64,
}

fn root(conn: &Connection) -> CoreResult<i64> {
    org::root(conn)?.ok_or_else(|| CoreError::Invalid("the organization isn't set up yet".into()))
}

/// Checks that the caller may manage integrations (owner and admins).
/// Checks the caller manages integrations (owner and admins); returns the root.
pub fn guard(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    let root = root(conn)?;
    authorize(conn, ctx, cap::INTEGRATIONS_MANAGE, root)?;
    Ok(root)
}

fn last4(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

/// Every card, connected or not.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Card>> {
    guard(conn, ctx)?;
    let mut out = Vec::new();
    for s in SERVICES {
        out.push(card(conn, ctx.now_ns, *s)?);
    }
    Ok(out)
}

fn card(conn: &Connection, now_ns: u64, s: Service) -> CoreResult<Card> {
    let row = conn
        .query_row(
            "SELECT key_last4, sender, status, status_detail, last_test_ns, active_from_ns
             FROM integration WHERE service = ?1",
            [s.key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()?;
    Ok(match row {
        None => Card {
            service: s.key,
            name: s.name,
            needs_sender: s.needs_sender,
            connected: false,
            key_last4: None,
            sender: None,
            status: None,
            status_detail: None,
            last_test_ns: None,
            starts_at_ns: None,
        },
        Some((l4, sender, status, detail, tested, from)) => Card {
            service: s.key,
            name: s.name,
            needs_sender: s.needs_sender,
            connected: true,
            key_last4: Some(l4),
            sender,
            status: Some(Status::from_key(&status)),
            status_detail: detail,
            last_test_ns: tested.map(|t| t as u64),
            starts_at_ns: ((from as u64) > now_ns).then_some(from as u64),
        },
    })
}

/// Saves a key (replacing any earlier one) and, for email, the sender address.
pub fn connect(
    conn: &Connection,
    ctx: &Ctx,
    service_key: &str,
    secret: &str,
    sender: Option<&str>,
) -> CoreResult<Card> {
    let root = guard(conn, ctx)?;
    let s = service(service_key)?;
    let secret = secret.trim();
    if secret.len() < 8
        || secret.len() > 512
        || secret.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(CoreError::Invalid(
            "that doesn't look like a key: paste it exactly as the service shows it".into(),
        ));
    }
    if s.key.starts_with("plaid") && crate::plaid::Keys::parse(secret).is_none() {
        return Err(CoreError::Invalid(
            "paste Plaid's client id and secret as client_id:secret".into(),
        ));
    }
    let sender = match (s.needs_sender, sender) {
        (true, Some(addr)) => Some(email::valid_sender(addr)?),
        (true, None) => {
            return Err(CoreError::Invalid(
                "add the sender address, for example Business OS <hello@yourdomain.com>".into(),
            ))
        }
        (false, _) => None,
    };
    let active_from = if s.delayed {
        ctx.now_ns.saturating_add(HIGH_RISK_DELAY_NS)
    } else {
        ctx.now_ns
    };
    let l4 = last4(secret);
    let replaced: bool = conn
        .query_row(
            "SELECT 1 FROM integration WHERE service = ?1",
            [s.key],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    conn.execute(
        "INSERT INTO integration
             (service, secret, key_last4, sender, status, status_detail, last_test_ns,
              active_from_ns, connected_by, connected_at_ns)
         VALUES (?1, ?2, ?3, ?4, 'untested', NULL, NULL, ?5, ?6, ?7)
         ON CONFLICT (service) DO UPDATE SET
             secret = excluded.secret, key_last4 = excluded.key_last4, sender = excluded.sender,
             status = 'untested', status_detail = NULL, last_test_ns = NULL,
             active_from_ns = excluded.active_from_ns, connected_by = excluded.connected_by,
             connected_at_ns = excluded.connected_at_ns",
        (
            s.key,
            secret.as_bytes(),
            &l4,
            &sender,
            active_from as i64,
            &ctx.actor,
            ctx.now_ns as i64,
        ),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if s.delayed {
            "integration.connect.delayed"
        } else {
            "integration.connect"
        })
        .node(root)
        .record(&format!("integration:{}", s.key))
        .after(format!("{}|{l4}|{sender:?}", s.key).as_bytes()),
    )?;
    let verb = if replaced { "changed" } else { "connected" };
    let mut text = format!("{} was {verb} by {} (key ending {l4}).", s.name, ctx.actor);
    if s.delayed {
        text.push_str(" It starts in 24 hours. If you didn't expect this, open Admin, Integrations and disconnect it.");
    } else {
        text.push_str(" If you didn't expect this, open Admin, Integrations and disconnect it.");
    }
    email::notify_owner(conn, ctx, &format!("{} {verb}", s.name), &text)?;
    card(conn, ctx.now_ns, s)
}

/// Replaces a stored key with what the service gave in exchange for it (the
/// SimpleFIN access address for its setup token), only while the stored key is
/// still `exchanged`: a key pasted again during the exchange is kept, and this
/// returns false (#195). System only; the waiting period is kept. Audited
/// without the key.
pub fn exchange_secret(
    conn: &Connection,
    ctx: &Ctx,
    service_key: &str,
    exchanged: &str,
    secret: &str,
) -> CoreResult<bool> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system exchanges keys".into()));
    }
    let s = service(service_key)?;
    let n = conn.execute(
        "UPDATE integration SET secret = ?2, key_last4 = ?3 WHERE service = ?1 AND secret = ?4",
        (
            s.key,
            secret.as_bytes(),
            last4(secret),
            exchanged.as_bytes(),
        ),
    )?;
    if n == 0 {
        return Ok(false);
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("integration.exchange").record(&format!("integration:{}", s.key)),
    )?;
    Ok(true)
}

/// The stored key even while the connection waits its 24 hours (to exchange a
/// one-time token at once). System only.
pub fn waiting_secret(
    conn: &Connection,
    ctx: &Ctx,
    service_key: &str,
) -> CoreResult<Option<String>> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system reads keys".into()));
    }
    let k: Option<Vec<u8>> = conn
        .query_row(
            "SELECT secret FROM integration WHERE service = ?1",
            [service_key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(k.and_then(|k| String::from_utf8(k).ok()))
}

/// Removes a connection and its key. Also cancels a waiting one.
pub fn disconnect(conn: &Connection, ctx: &Ctx, service_key: &str) -> CoreResult<()> {
    let root = guard(conn, ctx)?;
    let s = service(service_key)?;
    let n = conn.execute("DELETE FROM integration WHERE service = ?1", [s.key])?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("{} is not connected", s.name)));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("integration.disconnect")
            .node(root)
            .record(&format!("integration:{}", s.key)),
    )?;
    email::notify_owner(
        conn,
        ctx,
        &format!("{} disconnected", s.name),
        &format!("{} was disconnected by {}.", s.name, ctx.actor),
    )?;
    Ok(())
}

/// The key and sender for a started connection, for the canister's outcall only.
/// Never return this from a method or put it in a log.
pub fn secret_for(
    conn: &Connection,
    now_ns: u64,
    service_key: &str,
) -> CoreResult<Option<(String, Option<String>)>> {
    let row: Option<(Vec<u8>, Option<String>, i64)> = conn
        .query_row(
            "SELECT secret, sender, active_from_ns FROM integration WHERE service = ?1",
            [service_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row
        .filter(|(_, _, from)| *from as u64 <= now_ns)
        .and_then(|(secret, sender, _)| String::from_utf8(secret).ok().map(|s| (s, sender))))
}

/// A connection's status, if connected (no key, no caller check: for the mailer).
pub fn status_of(conn: &Connection, service_key: &str) -> CoreResult<Option<Status>> {
    Ok(conn
        .query_row(
            "SELECT status FROM integration WHERE service = ?1",
            [service_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|k| Status::from_key(&k)))
}

/// Checks the caller may test, and returns what the test call needs.
pub fn begin_test(
    conn: &Connection,
    ctx: &Ctx,
    service_key: &str,
) -> CoreResult<(String, Option<String>)> {
    guard(conn, ctx)?;
    let s = service(service_key)?;
    secret_for(conn, ctx.now_ns, s.key)?.ok_or_else(|| {
        CoreError::Invalid(format!("{} isn't connected, or hasn't started yet", s.name))
    })
}

/// Records a test result (by a person) or a problem found while sending (by
/// the system, `ctx` = system), shown on the card.
pub fn record_status(
    conn: &Connection,
    ctx: &Ctx,
    service_key: &str,
    ok: bool,
    detail: &str,
) -> CoreResult<Card> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        guard(conn, ctx)?;
    }
    let s = service(service_key)?;
    let detail: String = detail.chars().take(200).collect();
    let status = if ok { Status::Ok } else { Status::Error };
    let n = conn.execute(
        "UPDATE integration SET status = ?2, status_detail = ?3, last_test_ns = ?4 WHERE service = ?1",
        (s.key, status.key(), &detail, ctx.now_ns as i64),
    )?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("{} is not connected", s.name)));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("integration.test")
            .record(&format!("integration:{}", s.key))
            .after(status.key().as_bytes()),
    )?;
    card(conn, ctx.now_ns, s)
}

/// The email card's extra facts. Integrations managers only.
pub fn email_summary(conn: &Connection, ctx: &Ctx) -> CoreResult<EmailSummary> {
    guard(conn, ctx)?;
    let (queued, failed) = email::counts(conn)?;
    Ok(EmailSummary {
        owner_alert_address: email::owner_address(conn)?,
        queued,
        failed,
    })
}

/// Sets where owner alerts go. The owner only: an admin can't redirect the alerts
/// that watch admins. The address must be the owner's own confirmed email
/// (decision 0042), so alerts never go to a mailbox nobody proved. Both the old
/// and the new address are told.
pub fn set_owner_alert_address(conn: &Connection, ctx: &Ctx, addr: &str) -> CoreResult<()> {
    let root = root(conn)?;
    authorize(conn, ctx, cap::OWNER_ALERTS, root)?;
    if !crate::email_confirm::is_confirmed(conn, &ctx.actor, addr)? {
        return Err(CoreError::Invalid(
            "owner alerts go only to your own confirmed email; confirm it in Me first".into(),
        ));
    }
    let addr = email::valid_address(addr)?;
    // Saving the address that is already set changes nothing and emails no one,
    // so repeated presses of Save don't fill the owner's inbox.
    if email::owner_address(conn)?.is_some_and(|a| a.eq_ignore_ascii_case(&addr)) {
        return Ok(());
    }
    let before = email::set_owner_address(conn, &addr)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("notify.owner_address")
            .node(root)
            .after(addr.as_bytes()),
    )?;
    let text = format!("Business OS alerts for the owner now go to {addr}.");
    email::enqueue(
        conn,
        ctx,
        "owner_alert",
        &addr,
        "Owner alerts address set",
        &text,
        None,
    )?;
    if let Some(old) = before.filter(|o| *o != addr) {
        email::enqueue(
            conn,
            ctx,
            "owner_alert",
            &old,
            "Owner alerts address changed",
            &text,
            None,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, ADMIN, MANAGER, NOW, OWNER, STAFF};

    const KEY: &str = "re_TestKey_abcdefWXYZ";

    fn all_text(conn: &Connection) -> String {
        // Everything a person or a log could read back: audit rows and the outbox.
        let mut s = String::new();
        let mut q = conn
            .prepare("SELECT action, COALESCE(record,''), actor FROM audit_event")
            .unwrap();
        for r in q
            .query_map([], |r| {
                Ok(format!(
                    "{}{}{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?
                ))
            })
            .unwrap()
        {
            s.push_str(&r.unwrap());
        }
        let mut q = conn
            .prepare(
                "SELECT subject, COALESCE(body_text,''), COALESCE(last_error,'') FROM email_outbox",
            )
            .unwrap();
        for r in q
            .query_map([], |r| {
                Ok(format!(
                    "{}{}{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?
                ))
            })
            .unwrap()
        {
            s.push_str(&r.unwrap());
        }
        s
    }

    /// Acceptance criterion: no method ever returns the key; the card shows only
    /// "connected" and the last 4 characters.
    #[test]
    fn a_saved_key_is_never_returned_or_logged() {
        let s = sample();
        email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let card = connect(
            &s.conn,
            &ctx(ADMIN),
            "resend",
            KEY,
            Some("Biz <hi@example.com>"),
        )
        .unwrap();
        assert!(card.connected);
        assert_eq!(card.key_last4.as_deref(), Some("WXYZ"));
        assert_eq!(card.status, Some(Status::Untested));
        let shown = format!(
            "{card:?}{:?}{:?}",
            list(&s.conn, &ctx(OWNER)).unwrap(),
            email_summary(&s.conn, &ctx(OWNER)).unwrap()
        );
        assert!(
            !shown.contains(KEY) && !shown.contains("TestKey"),
            "{shown}"
        );
        let logged = all_text(&s.conn);
        assert!(
            !logged.contains(KEY) && !logged.contains("TestKey"),
            "{logged}"
        );
        // The owner was told, without the key.
        assert!(logged.contains("Email (Resend) connected"));
        // Only the outcall path can read it.
        assert_eq!(secret_for(&s.conn, NOW, "resend").unwrap().unwrap().0, KEY);
    }

    /// Acceptance criterion: staff (and anyone without the capability) are denied.
    #[test]
    fn staff_and_managers_are_denied() {
        let s = sample();
        for who in [STAFF, MANAGER] {
            assert!(matches!(
                list(&s.conn, &ctx(who)),
                Err(CoreError::Denied(_))
            ));
            assert!(matches!(
                connect(&s.conn, &ctx(who), "resend", KEY, Some("hi@example.com")),
                Err(CoreError::Denied(_))
            ));
            assert!(matches!(
                begin_test(&s.conn, &ctx(who), "resend"),
                Err(CoreError::Denied(_))
            ));
            assert!(matches!(
                disconnect(&s.conn, &ctx(who), "resend"),
                Err(CoreError::Denied(_))
            ));
        }
        assert_eq!(list(&s.conn, &ctx(ADMIN)).unwrap().len(), SERVICES.len());
    }

    #[test]
    fn test_results_show_on_the_card_plainly() {
        let s = sample();
        connect(&s.conn, &ctx(OWNER), "resend", KEY, Some("hi@example.com")).unwrap();
        assert_eq!(begin_test(&s.conn, &ctx(ADMIN), "resend").unwrap().0, KEY);
        let card = record_status(
            &s.conn,
            &ctx(ADMIN),
            "resend",
            false,
            "Resend did not accept the key.",
        )
        .unwrap();
        assert_eq!(card.status, Some(Status::Error));
        assert_eq!(
            card.status_detail.as_deref(),
            Some("Resend did not accept the key.")
        );
        let card = record_status(&s.conn, &Ctx::system(NOW + 1), "resend", true, "").unwrap();
        assert_eq!(card.status, Some(Status::Ok));
    }

    #[test]
    fn replacing_and_disconnecting() {
        let s = sample();
        connect(&s.conn, &ctx(OWNER), "resend", KEY, Some("hi@example.com")).unwrap();
        let c = connect(
            &s.conn,
            &ctx(OWNER),
            "resend",
            "re_another_key_1234",
            Some("hi@example.com"),
        )
        .unwrap();
        assert_eq!(c.key_last4.as_deref(), Some("1234"));
        disconnect(&s.conn, &ctx(ADMIN), "resend").unwrap();
        assert_eq!(secret_for(&s.conn, NOW, "resend").unwrap(), None);
        assert!(!list(&s.conn, &ctx(OWNER)).unwrap()[0].connected);
        assert!(matches!(
            disconnect(&s.conn, &ctx(ADMIN), "resend"),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn bad_input_is_refused() {
        let s = sample();
        assert!(connect(
            &s.conn,
            &ctx(OWNER),
            "resend",
            "short",
            Some("hi@example.com")
        )
        .is_err());
        assert!(connect(
            &s.conn,
            &ctx(OWNER),
            "resend",
            "has space in it",
            Some("hi@example.com")
        )
        .is_err());
        assert!(connect(&s.conn, &ctx(OWNER), "resend", KEY, None).is_err());
        assert!(connect(&s.conn, &ctx(OWNER), "resend", KEY, Some("not an address")).is_err());
        assert!(connect(&s.conn, &ctx(OWNER), "nope", KEY, None).is_err());
    }

    #[test]
    fn bank_connections_wait_24_hours() {
        let s = sample();
        let c = connect(&s.conn, &ctx(ADMIN), "test-bank", KEY, None).unwrap();
        assert_eq!(c.starts_at_ns, Some(NOW + HIGH_RISK_DELAY_NS));
        assert_eq!(
            secret_for(&s.conn, NOW, "test-bank").unwrap(),
            None,
            "not started"
        );
        assert!(secret_for(&s.conn, NOW + HIGH_RISK_DELAY_NS, "test-bank")
            .unwrap()
            .is_some());
        let actions = all_text(&s.conn);
        assert!(actions.contains("integration.connect.delayed"));
    }

    #[test]
    fn only_the_owner_sets_the_alert_address() {
        let s = sample();
        assert!(matches!(
            set_owner_alert_address(&s.conn, &ctx(MANAGER), "manager@example.com"),
            Err(CoreError::Denied(_))
        ));
        // Only a confirmed address of the owner's own.
        assert!(matches!(
            set_owner_alert_address(&s.conn, &ctx(OWNER), "owner@example.com"),
            Err(CoreError::Invalid(_))
        ));
        crate::email_confirm::confirm_for_test(&s.conn, OWNER, "owner@example.com");
        set_owner_alert_address(&s.conn, &ctx(OWNER), "owner@example.com").unwrap();
        // Saving the same address again sends nothing more.
        set_owner_alert_address(&s.conn, &ctx(OWNER), " owner@example.com ").unwrap();
        assert_eq!(email::counts(&s.conn).unwrap().0, 1);
        assert!(set_owner_alert_address(&s.conn, &ctx(OWNER), "new@example.com").is_err());
        crate::email_confirm::confirm_for_test(&s.conn, OWNER, "new@example.com");
        set_owner_alert_address(&s.conn, &ctx(OWNER), "new@example.com").unwrap();
        // Set once (1 email), changed (new and old address told: 2 more).
        assert_eq!(email::counts(&s.conn).unwrap().0, 3);
        assert_eq!(
            email_summary(&s.conn, &ctx(ADMIN))
                .unwrap()
                .owner_alert_address
                .as_deref(),
            Some("new@example.com")
        );
    }

    #[test]
    fn a_key_pasted_again_during_a_claim_is_kept() {
        let s = sample();
        let sys = Ctx::system(NOW);
        connect(&s.conn, &ctx(OWNER), "simplefin", "OLD-SETUP-TOKEN", None).unwrap();
        // The owner pastes a new token while the old one's claim is out.
        connect(&s.conn, &ctx(OWNER), "simplefin", "NEW-SETUP-TOKEN", None).unwrap();
        let swapped = exchange_secret(
            &s.conn,
            &sys,
            "simplefin",
            "OLD-SETUP-TOKEN",
            "https://u:p@bridge.simplefin.org/simplefin",
        )
        .unwrap();
        assert!(!swapped);
        assert_eq!(
            waiting_secret(&s.conn, &sys, "simplefin")
                .unwrap()
                .as_deref(),
            Some("NEW-SETUP-TOKEN")
        );
        assert!(exchange_secret(
            &s.conn,
            &sys,
            "simplefin",
            "NEW-SETUP-TOKEN",
            "https://u:p@bridge.simplefin.org/simplefin"
        )
        .unwrap());
    }
}
