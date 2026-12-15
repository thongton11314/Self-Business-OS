//! Email: the outbox and Resend's request and reply formats (#70; decision 0020 #1).
//!
//! Modules queue an email with [`enqueue`] inside their own transaction, so an
//! email exists only if the change that caused it was saved. The canister sends
//! due emails by timer (one non-replicated outcall each, with an idempotency key so
//! a retry never sends twice), then records the outcome here. Failures retry with
//! growing waits; after [`MAX_ATTEMPTS`] the email is marked failed and shows on
//! the Integrations card. The body is removed once an email is sent or given up.

use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Attempts before an email is given up.
pub const MAX_ATTEMPTS: u32 = 6;

/// Wait before attempt n+1 (seconds): 1 min, 5 min, 30 min, 2 h, 6 h.
const BACKOFF_S: [u64; 5] = [60, 300, 1_800, 7_200, 21_600];

/// Longest subject and body accepted.
const MAX_SUBJECT: usize = 200;
const MAX_BODY: usize = 100_000;

/// Resend's test inbox: accepts mail without delivering it to a person.
pub const TEST_INBOX: &str = "delivered@resend.dev";

const NS: u64 = 1_000_000_000;

/// A checked email address (one address, no display name).
pub fn valid_address(addr: &str) -> CoreResult<String> {
    let a = addr.trim();
    let bad = || CoreError::Invalid(format!("'{a}' is not an email address"));
    if a.len() > 254
        || a.chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c))
    {
        return Err(bad());
    }
    let (local, domain) = a.split_once('@').ok_or_else(bad)?;
    if local.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Err(bad());
    }
    Ok(a.to_string())
}

/// A checked sender: `name@domain` or `Display Name <name@domain>`.
pub fn valid_sender(sender: &str) -> CoreResult<String> {
    let s = sender.trim();
    if let Some((name, rest)) = s.split_once('<') {
        let addr = rest.strip_suffix('>').ok_or_else(|| {
            CoreError::Invalid("the sender should look like Name <you@yourdomain.com>".into())
        })?;
        let name = name.trim();
        if name.len() > 80 || name.chars().any(|c| c.is_control() || "<>\"".contains(c)) {
            return Err(CoreError::Invalid(
                "the sender name has characters email can't use".into(),
            ));
        }
        let addr = valid_address(addr)?;
        return Ok(if name.is_empty() {
            addr
        } else {
            format!("{name} <{addr}>")
        });
    }
    valid_address(s)
}

/// One queued email, ready to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxEmail {
    pub id: i64,
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
    pub attempts: u32,
}

/// Queues an email. `kind` names what it is for (for example `owner_alert`,
/// `invitation`). Returns its id.
pub fn enqueue(
    conn: &Connection,
    ctx: &Ctx,
    kind: &str,
    to: &str,
    subject: &str,
    text: &str,
    html: Option<&str>,
) -> CoreResult<i64> {
    let to = valid_address(to)?;
    if subject.trim().is_empty() || subject.len() > MAX_SUBJECT || subject.contains(['\r', '\n']) {
        return Err(CoreError::Invalid(
            "the subject must be one line of up to 200 characters".into(),
        ));
    }
    if text.len() > MAX_BODY || html.is_some_and(|h| h.len() > MAX_BODY) {
        return Err(CoreError::Invalid("the email is too long".into()));
    }
    conn.execute(
        "INSERT INTO email_outbox
             (kind, to_addr, subject, body_text, body_html, status, next_attempt_ns, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?6)",
        (kind, &to, subject.trim(), text, html, ctx.now_ns as i64),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("email.queue")
            .record(&format!("email:{id}"))
            .after(format!("{kind}|{to}").as_bytes()),
    )?;
    Ok(id)
}

/// The address owner alerts go to, if the owner set one.
pub fn owner_address(conn: &Connection) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM notify_setting WHERE key = 'owner_email'",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// Sets where owner alerts go. The caller checks `owner.alerts` first. Returns
/// the earlier address.
pub fn set_owner_address(conn: &Connection, addr: &str) -> CoreResult<Option<String>> {
    let addr = valid_address(addr)?;
    let before = owner_address(conn)?;
    conn.execute(
        "INSERT INTO notify_setting (key, value) VALUES ('owner_email', ?1)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [&addr],
    )?;
    Ok(before)
}

/// Queues an alert for the owner (every settings change, 0003 #9). Goes to the
/// alert address the owner set and, when there are several owners, to each
/// owner's confirmed email too, once per address (decision 0049). Returns the
/// first email's id, or none when nobody can be reached.
pub fn notify_owner(
    conn: &Connection,
    ctx: &Ctx,
    subject: &str,
    text: &str,
) -> CoreResult<Option<i64>> {
    let mut to: Vec<String> = owner_address(conn)?.into_iter().collect();
    let owners = crate::owners::owner_principals(conn, ctx.now_ns)?;
    if owners.len() > 1 {
        for who in owners {
            if let Some(addr) = crate::email_confirm::confirmed_email(conn, &who)? {
                if !to.iter().any(|a| a.eq_ignore_ascii_case(&addr)) {
                    to.push(addr);
                }
            }
        }
    }
    let mut first = None;
    for addr in to {
        let id = enqueue(conn, ctx, "owner_alert", &addr, subject, text, None)?;
        first.get_or_insert(id);
    }
    Ok(first)
}

/// Emails due now, oldest first.
pub fn due(conn: &Connection, now_ns: u64, limit: u32) -> CoreResult<Vec<OutboxEmail>> {
    let mut s = conn.prepare_cached(
        "SELECT id, to_addr, subject, COALESCE(body_text, ''), body_html, attempts
         FROM email_outbox WHERE status = 'queued' AND next_attempt_ns <= ?1
         ORDER BY next_attempt_ns, id LIMIT ?2",
    )?;
    let rows = s.query_map((now_ns as i64, limit), |r| {
        Ok(OutboxEmail {
            id: r.get(0)?,
            to: r.get(1)?,
            subject: r.get(2)?,
            text: r.get(3)?,
            html: r.get(4)?,
            attempts: r.get::<_, i64>(5)? as u32,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// When the next queued email is due, if any.
pub fn next_due_ns(conn: &Connection) -> CoreResult<Option<u64>> {
    let t: Option<i64> = conn.query_row(
        "SELECT MIN(next_attempt_ns) FROM email_outbox WHERE status = 'queued'",
        [],
        |r| r.get(0),
    )?;
    Ok(t.map(|t| t.max(0) as u64))
}

/// Queued and failed counts, for the Integrations card.
pub fn counts(conn: &Connection) -> CoreResult<(u64, u64)> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FILTER (WHERE status = 'queued'), COUNT(*) FILTER (WHERE status = 'failed')
         FROM email_outbox",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )?)
}

/// Records a delivered email and drops its body.
pub fn mark_sent(conn: &Connection, ctx: &Ctx, id: i64, provider_id: &str) -> CoreResult<()> {
    let n = conn.execute(
        "UPDATE email_outbox SET status = 'sent', sent_at_ns = ?2, provider_id = ?3,
             attempts = attempts + 1, body_text = NULL, body_html = NULL, last_error = NULL
         WHERE id = ?1 AND status = 'queued'",
        (id, ctx.now_ns as i64, provider_id),
    )?;
    if n == 1 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("email.sent").record(&format!("email:{id}")),
        )?;
    }
    Ok(())
}

/// Records a failed attempt. `permanent` failures (a refused address) and the
/// last attempt mark the email failed; others wait and retry.
pub fn mark_attempt_failed(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    error: &str,
    permanent: bool,
) -> CoreResult<()> {
    let attempts: Option<i64> = conn
        .query_row(
            "SELECT attempts FROM email_outbox WHERE id = ?1 AND status = 'queued'",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(attempts) = attempts else {
        return Ok(());
    };
    let attempts = attempts as u32 + 1;
    let error: String = error.chars().take(200).collect();
    if permanent || attempts >= MAX_ATTEMPTS {
        conn.execute(
            "UPDATE email_outbox SET status = 'failed', attempts = ?2, last_error = ?3,
                 body_text = NULL, body_html = NULL
             WHERE id = ?1",
            (id, attempts as i64, &error),
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("email.failed").record(&format!("email:{id}")),
        )?;
    } else {
        let wait = BACKOFF_S[(attempts as usize - 1).min(BACKOFF_S.len() - 1)] * NS;
        conn.execute(
            "UPDATE email_outbox SET attempts = ?2, last_error = ?3, next_attempt_ns = ?4 WHERE id = ?1",
            (id, attempts as i64, &error, ctx.now_ns.saturating_add(wait) as i64),
        )?;
    }
    Ok(())
}

/// Resend's API: request body and how to read its replies.
pub mod resend {
    use serde::Deserialize;

    pub const URL: &str = "https://api.resend.com/emails";

    /// What a reply means for the email and for the connection.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Outcome {
        /// Accepted; Resend's id for the email.
        Sent(String),
        /// The key was refused (wrong, revoked or without send rights).
        KeyRejected(String),
        /// The sender's domain isn't verified in Resend yet.
        DomainNotVerified(String),
        /// This email can never be sent (for example a refused address).
        Permanent(String),
        /// Try again later (rate limit, outage).
        Retry(String),
    }

    #[derive(Deserialize)]
    struct Accepted {
        id: String,
    }

    #[derive(Deserialize, Default)]
    struct Problem {
        #[serde(default)]
        name: String,
        #[serde(default)]
        message: String,
    }

    /// JSON body for one email.
    pub fn body(from: &str, to: &str, subject: &str, text: &str, html: Option<&str>) -> Vec<u8> {
        let mut v = serde_json::json!({
            "from": from,
            "to": [to],
            "subject": subject,
            "text": text,
        });
        if let Some(h) = html {
            v["html"] = serde_json::Value::String(h.to_string());
        }
        serde_json::to_vec(&v).expect("a JSON value always serializes")
    }

    /// Headers for one email. The key goes only into this request.
    pub fn headers(key: &str, idempotency_key: &str) -> Vec<(String, String)> {
        vec![
            ("authorization".into(), format!("Bearer {key}")),
            ("content-type".into(), "application/json".into()),
            ("idempotency-key".into(), idempotency_key.into()),
            ("user-agent".into(), "business-os".into()),
        ]
    }

    /// Reads Resend's reply. Messages are plain and never contain the key.
    pub fn classify(status: u16, body: &[u8]) -> Outcome {
        if (200..300).contains(&status) {
            return match serde_json::from_slice::<Accepted>(body) {
                Ok(a) if !a.id.is_empty() && a.id.len() <= 100 => Outcome::Sent(a.id),
                _ => {
                    Outcome::Retry("Resend accepted the email but its reply was unreadable".into())
                }
            };
        }
        let p: Problem = serde_json::from_slice(body).unwrap_or_default();
        let message: String = p.message.chars().take(160).collect();
        let lower = message.to_ascii_lowercase();
        match status {
            401 => Outcome::KeyRejected("Resend did not accept the key. Paste a new sending key.".into()),
            403 if lower.contains("not verified") || lower.contains("verify a domain") || lower.contains("testing emails") => {
                Outcome::DomainNotVerified(
                    "Your sending domain isn't verified in Resend yet. Finish the DNS step in Resend, then test again.".into(),
                )
            }
            403 if p.name.contains("api_key") => Outcome::KeyRejected(
                "This key can't send email. Create a key with sending access in Resend.".into(),
            ),
            403 => Outcome::Permanent(format!("Resend refused this email: {message}")),
            409 => Outcome::Retry("Resend is still handling an earlier try of this email".into()),
            422 if p.name == "invalid_from_address" => Outcome::DomainNotVerified(
                "The sender address isn't valid for your Resend domain.".into(),
            ),
            400 | 422 => Outcome::Permanent(format!("Resend refused this email: {message}")),
            429 => Outcome::Retry("Resend's sending limit was reached; trying again shortly".into()),
            _ => Outcome::Retry(format!("Resend is unavailable (status {status}); trying again later")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resend::{self, Outcome};
    use super::*;

    fn ctx(now_ns: u64) -> Ctx {
        Ctx::system(now_ns)
    }

    #[test]
    fn addresses_and_senders_are_checked() {
        assert_eq!(
            valid_address(" a.b@example.com ").unwrap(),
            "a.b@example.com"
        );
        for bad in [
            "",
            "no-at",
            "a@b",
            "a@@b.com",
            "a b@c.com",
            "a@b.com,c@d.com",
            "@b.com",
            "a@.com",
        ] {
            assert!(valid_address(bad).is_err(), "{bad}");
        }
        assert_eq!(
            valid_sender("Business OS <hello@example.com>").unwrap(),
            "Business OS <hello@example.com>"
        );
        assert_eq!(
            valid_sender("hello@example.com").unwrap(),
            "hello@example.com"
        );
        assert!(valid_sender("Name <hello@example.com").is_err());
        assert!(valid_sender("Na\"me <hello@example.com>").is_err());
    }

    #[test]
    fn queued_email_is_sent_once_and_its_body_dropped() {
        let c = crate::test_db();
        let id = enqueue(
            &c,
            &ctx(10),
            "test",
            "x@example.com",
            "Hello",
            "Body",
            Some("<p>Body</p>"),
        )
        .unwrap();
        assert_eq!(next_due_ns(&c).unwrap(), Some(10));
        let due_now = due(&c, 10, 10).unwrap();
        assert_eq!(due_now.len(), 1);
        assert_eq!(due_now[0].html.as_deref(), Some("<p>Body</p>"));
        mark_sent(&c, &ctx(20), id, "re_123").unwrap();
        mark_sent(&c, &ctx(21), id, "re_456").unwrap(); // a late duplicate changes nothing
        assert!(due(&c, 100, 10).unwrap().is_empty());
        let (body, provider): (Option<String>, String) = c
            .query_row(
                "SELECT body_text, provider_id FROM email_outbox WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((body, provider.as_str()), (None, "re_123"));
        assert_eq!(counts(&c).unwrap(), (0, 0));
    }

    #[test]
    fn failures_back_off_then_give_up() {
        let c = crate::test_db();
        let id = enqueue(&c, &ctx(0), "test", "x@example.com", "Hi", "Body", None).unwrap();
        let mut now = 0;
        for attempt in 1..MAX_ATTEMPTS {
            mark_attempt_failed(&c, &ctx(now), id, "Resend is unavailable", false).unwrap();
            let next = next_due_ns(&c).unwrap().unwrap();
            assert_eq!(next - now, BACKOFF_S[(attempt as usize - 1).min(4)] * NS);
            assert!(due(&c, next - 1, 10).unwrap().is_empty(), "waits");
            now = next;
        }
        mark_attempt_failed(&c, &ctx(now), id, "Resend is unavailable", false).unwrap();
        assert_eq!(next_due_ns(&c).unwrap(), None);
        assert_eq!(counts(&c).unwrap(), (0, 1));
    }

    #[test]
    fn a_permanent_failure_stops_at_once() {
        let c = crate::test_db();
        let id = enqueue(&c, &ctx(0), "test", "x@example.com", "Hi", "Body", None).unwrap();
        mark_attempt_failed(&c, &ctx(1), id, "refused", true).unwrap();
        assert_eq!(counts(&c).unwrap(), (0, 1));
    }

    #[test]
    fn bad_emails_are_refused() {
        let c = crate::test_db();
        assert!(enqueue(&c, &ctx(0), "t", "nope", "Hi", "B", None).is_err());
        assert!(enqueue(&c, &ctx(0), "t", "x@example.com", "Two\nlines", "B", None).is_err());
        assert!(enqueue(&c, &ctx(0), "t", "x@example.com", "", "B", None).is_err());
    }

    #[test]
    fn owner_alerts_wait_for_an_address() {
        let c = crate::test_db();
        assert_eq!(notify_owner(&c, &ctx(0), "Changed", "Text").unwrap(), None);
        assert_eq!(set_owner_address(&c, "owner@example.com").unwrap(), None);
        assert!(notify_owner(&c, &ctx(0), "Changed", "Text")
            .unwrap()
            .is_some());
        assert_eq!(
            set_owner_address(&c, "new@example.com").unwrap().as_deref(),
            Some("owner@example.com")
        );
    }

    #[test]
    fn resend_body_and_headers() {
        let b: serde_json::Value = serde_json::from_slice(&resend::body(
            "A <a@x.com>",
            "b@y.com",
            "S",
            "T",
            Some("<p>T</p>"),
        ))
        .unwrap();
        assert_eq!(b["to"][0], "b@y.com");
        assert_eq!(b["html"], "<p>T</p>");
        let h = resend::headers("re_secret", "org-1");
        assert!(h.contains(&("idempotency-key".into(), "org-1".into())));
    }

    #[test]
    fn resend_replies_are_read_plainly() {
        assert_eq!(
            resend::classify(200, br#"{"id":"49a3999c"}"#),
            Outcome::Sent("49a3999c".into())
        );
        assert!(matches!(
            resend::classify(
                401,
                br#"{"statusCode":401,"name":"missing_api_key","message":"Missing API Key"}"#
            ),
            Outcome::KeyRejected(_)
        ));
        assert!(matches!(
            resend::classify(
                403,
                br#"{"statusCode":403,"name":"validation_error","message":"The example.com domain is not verified. Please, add and verify your domain on https://resend.com/domains"}"#
            ),
            Outcome::DomainNotVerified(_)
        ));
        assert!(matches!(
            resend::classify(403, br#"{"name":"restricted_api_key","message":"This API key is restricted to only send emails"}"#),
            Outcome::KeyRejected(_)
        ));
        assert!(matches!(resend::classify(429, b"{}"), Outcome::Retry(_)));
        assert!(matches!(
            resend::classify(503, b"<html>"),
            Outcome::Retry(_)
        ));
        assert!(matches!(
            resend::classify(
                422,
                br#"{"name":"validation_error","message":"Invalid `to` field"}"#
            ),
            Outcome::Permanent(_)
        ));
        assert!(matches!(
            resend::classify(200, b"not json"),
            Outcome::Retry(_)
        ));
    }
}
