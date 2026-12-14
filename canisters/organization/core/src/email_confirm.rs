//! Email confirmation by one-time link (#369, decision 0042).
//!
//! A signed-in person types the address they want to confirm (Me suggests their
//! work email). A link with 32 random bytes (`/confirm-email#<code>`, in the
//! fragment so it never reaches a server log) is emailed there; the code is
//! never returned to the caller, so opening it proves control of the mailbox.
//! Only its SHA-256 is kept. It works once, within 24 hours, and only for the
//! same signed-in person. Asking again replaces any unused link. At most 5 links
//! a day per person; wrong codes count toward the same hourly limit as invite
//! links.
//!
//! A person's confirmed email is the newest address they confirmed. It belongs
//! to their sign-in, not to the staff directory, so nobody else (HR included)
//! can change it. Ownership handover and the owner alert address need it.

use crate::{audit, email, invitations, mail_text, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// How long a confirmation link works.
pub const LINK_TTL_NS: u64 = 24 * 60 * 60 * 1_000_000_000;
/// Random bytes in a code (shown as 64 hex characters).
pub const CODE_BYTES: usize = 32;
/// Links a person may ask for in a day.
pub const MAX_LINKS_PER_DAY: i64 = 5;
const DAY_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

/// A person's confirmed email and any link waiting to be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmailStatus {
    /// The address they confirmed, if any.
    pub confirmed: Option<String>,
    /// Where an unused, unexpired link was sent.
    pub pending: Option<String>,
    /// When that link stops working.
    pub link_expires_at_ns: Option<u64>,
    /// Their work email from the directory, to suggest.
    pub work_email: Option<String>,
}

fn hash(code: &str) -> [u8; 32] {
    Sha256::digest(code.trim().to_ascii_lowercase().as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor.is_empty() || ctx.actor == crate::access::ANONYMOUS {
        return Err(CoreError::Denied("sign in to confirm your email".into()));
    }
    Ok(())
}

/// The person's work email from the directory, if any.
fn work_email(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT work_email FROM person WHERE principal = ?1 AND work_email IS NOT NULL",
            [principal],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .filter(|e| !e.trim().is_empty()))
}

/// The newest address the person confirmed, if any.
pub fn confirmed_email(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT address FROM email_confirmation
             WHERE principal = ?1 AND confirmed_at_ns IS NOT NULL
             ORDER BY confirmed_at_ns DESC, id DESC LIMIT 1",
            [principal],
            |r| r.get(0),
        )
        .optional()?)
}

/// True if `address` is the person's confirmed email.
pub fn is_confirmed(conn: &Connection, principal: &str, address: &str) -> CoreResult<bool> {
    Ok(confirmed_email(conn, principal)?.is_some_and(|c| same(&c, address)))
}

/// The caller's confirmed email and any link waiting to be opened.
pub fn status(conn: &Connection, ctx: &Ctx) -> CoreResult<EmailStatus> {
    signed_in(ctx)?;
    let waiting: Option<(String, i64)> = conn
        .query_row(
            "SELECT address, expires_at_ns FROM email_confirmation
             WHERE principal = ?1 AND confirmed_at_ns IS NULL AND code_sha256 IS NOT NULL
               AND expires_at_ns > ?2
             ORDER BY id DESC LIMIT 1",
            (&ctx.actor, ctx.now_ns as i64),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(EmailStatus {
        confirmed: confirmed_email(conn, &ctx.actor)?,
        link_expires_at_ns: waiting.as_ref().map(|(_, t)| *t as u64),
        pending: waiting.map(|(a, _)| a),
        work_email: work_email(conn, &ctx.actor)?,
    })
}

/// Emails the caller a link that confirms `address` as theirs. `random` is
/// fresh randomness from the platform; `origin` is the app's address. Returns
/// when the link stops working.
pub fn send_link(
    conn: &Connection,
    ctx: &Ctx,
    origin: &str,
    address: &str,
    random: [u8; CODE_BYTES],
) -> CoreResult<u64> {
    signed_in(ctx)?;
    let origin = invitations::valid_origin(origin)?;
    let address = email::valid_address(address)?;
    if is_confirmed(conn, &ctx.actor, &address)? {
        return Err(CoreError::Invalid("that email is already confirmed".into()));
    }
    let sent_today: i64 = conn.query_row(
        "SELECT COUNT(*) FROM email_confirmation WHERE principal = ?1 AND created_at_ns > ?2",
        (&ctx.actor, ctx.now_ns.saturating_sub(DAY_NS) as i64),
        |r| r.get(0),
    )?;
    if sent_today >= MAX_LINKS_PER_DAY {
        return Err(CoreError::Invalid(
            "too many confirmation emails today; try again tomorrow".into(),
        ));
    }
    // Only the newest link works.
    conn.execute(
        "UPDATE email_confirmation SET code_sha256 = NULL
         WHERE principal = ?1 AND confirmed_at_ns IS NULL",
        [&ctx.actor],
    )?;
    let code = hex(&random);
    let expires = ctx.now_ns.saturating_add(LINK_TTL_NS);
    conn.execute(
        "INSERT INTO email_confirmation
             (principal, address, code_sha256, created_at_ns, expires_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            &ctx.actor,
            &address,
            hash(&code).as_slice(),
            ctx.now_ns as i64,
            expires as i64,
        ),
    )?;
    let lang = mail_text::lang_of(conn, &ctx.actor);
    let link = format!("{origin}/confirm-email#{code}");
    email::enqueue(
        conn,
        ctx,
        "email_confirm",
        &address,
        &mail_text::t(lang, "confirm.subject", &[]),
        &mail_text::t(lang, "confirm.body", &[("link", &link)]),
        None,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("email.confirm_sent").after(address.as_bytes()),
    )?;
    Ok(expires)
}

/// Confirms an address with the code from the link. Returns the address.
/// A wrong code is `Invalid`; the caller counts it toward the hourly limit.
pub fn confirm(conn: &Connection, ctx: &Ctx, code: &str) -> CoreResult<String> {
    signed_in(ctx)?;
    if invitations::failures(conn, &ctx.actor, ctx.now_ns)? >= invitations::MAX_FAILURES_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many tries with links; wait an hour and try again".into(),
        ));
    }
    let not_valid = || {
        CoreError::Invalid(
            "this confirmation link isn't valid; open the newest one, signed in as yourself".into(),
        )
    };
    if code.trim().len() != CODE_BYTES * 2 {
        return Err(not_valid());
    }
    let row: Option<(i64, String, String, i64)> = conn
        .query_row(
            "SELECT id, principal, address, expires_at_ns FROM email_confirmation
             WHERE code_sha256 = ?1 AND confirmed_at_ns IS NULL",
            [hash(code).as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, principal, address, expires)) = row else {
        return Err(not_valid());
    };
    if principal != ctx.actor {
        return Err(not_valid());
    }
    if ctx.now_ns >= expires as u64 {
        return Err(CoreError::Invalid(
            "this confirmation link has expired; send a new one from Me".into(),
        ));
    }
    conn.execute(
        "UPDATE email_confirmation SET confirmed_at_ns = ?2, code_sha256 = NULL WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("email.confirmed").after(address.as_bytes()),
    )?;
    Ok(address)
}

/// Tests elsewhere: `principal` has confirmed `address`.
#[cfg(test)]
pub(crate) fn confirm_for_test(conn: &Connection, principal: &str, address: &str) {
    conn.execute(
        "INSERT INTO email_confirmation (principal, address, created_at_ns, expires_at_ns, confirmed_at_ns)
         VALUES (?1, ?2, 0, 1, (SELECT COUNT(*) + 1 FROM email_confirmation))",
        (principal, address),
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    const CODE: [u8; CODE_BYTES] = [7; CODE_BYTES];
    const ORIGIN: &str = "https://app.icp0.io";

    /// The code the last link carried, read from the queued email.
    fn sent_code(s: &Sample) -> String {
        let body: String = s
            .conn
            .query_row(
                "SELECT body_text FROM email_outbox WHERE kind = 'email_confirm' ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let at = body.find("/confirm-email#").unwrap() + "/confirm-email#".len();
        body[at..at + CODE_BYTES * 2].to_string()
    }

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }

    #[test]
    fn the_link_confirms_only_for_its_owner_and_only_once() {
        let s = sample();
        assert_eq!(confirmed_email(&s.conn, OWNER).unwrap(), None);
        let expires =
            send_link(&s.conn, &at(OWNER, NOW), ORIGIN, "Owner@Example.com", CODE).unwrap();
        assert_eq!(expires, NOW + LINK_TTL_NS);
        // The code only travels by email.
        let code = sent_code(&s);
        assert_eq!(code, hex(&CODE));
        let st = status(&s.conn, &at(OWNER, NOW)).unwrap();
        assert_eq!(
            (st.pending.as_deref(), st.link_expires_at_ns),
            (Some("Owner@Example.com"), Some(expires))
        );
        // Someone else can't use it.
        assert!(matches!(
            confirm(&s.conn, &at(ADMIN, NOW), &code),
            Err(CoreError::Invalid(_))
        ));
        assert_eq!(
            confirm(&s.conn, &at(OWNER, NOW + 1), &code).unwrap(),
            "Owner@Example.com"
        );
        assert!(is_confirmed(&s.conn, OWNER, "owner@example.com").unwrap());
        assert!(!is_confirmed(&s.conn, ADMIN, "owner@example.com").unwrap());
        // Used up.
        assert!(confirm(&s.conn, &at(OWNER, NOW + 2), &code).is_err());
        assert!(send_link(
            &s.conn,
            &at(OWNER, NOW + 3),
            ORIGIN,
            "owner@example.com",
            CODE
        )
        .is_err());
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'email.confirmed' AND actor = ?1",
                [OWNER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    #[test]
    fn links_expire_and_only_the_newest_works() {
        let s = sample();
        send_link(
            &s.conn,
            &at(OWNER, NOW),
            ORIGIN,
            "a@example.com",
            [1; CODE_BYTES],
        )
        .unwrap();
        let first = sent_code(&s);
        send_link(
            &s.conn,
            &at(OWNER, NOW + 1),
            ORIGIN,
            "b@example.com",
            [2; CODE_BYTES],
        )
        .unwrap();
        let second = sent_code(&s);
        assert!(confirm(&s.conn, &at(OWNER, NOW + 2), &first).is_err());
        assert!(confirm(&s.conn, &at(OWNER, NOW + 1 + LINK_TTL_NS), &second).is_err());
        assert_eq!(confirmed_email(&s.conn, OWNER).unwrap(), None);
    }

    #[test]
    fn a_newer_confirmation_replaces_the_old_and_the_directory_cant_change_it() {
        let s = sample();
        send_link(
            &s.conn,
            &at(OWNER, NOW),
            ORIGIN,
            "old@example.com",
            [1; CODE_BYTES],
        )
        .unwrap();
        confirm(&s.conn, &at(OWNER, NOW + 1), &sent_code(&s)).unwrap();
        // HR editing the directory doesn't touch the confirmed email.
        s.conn
            .execute(
                "INSERT INTO person (display_name, work_email, principal, updated_by, updated_at_ns)
                 VALUES ('Owner', 'someone-else@example.com', ?1, 'hr', 0)",
                [OWNER],
            )
            .unwrap();
        assert_eq!(
            confirmed_email(&s.conn, OWNER).unwrap().as_deref(),
            Some("old@example.com")
        );
        assert_eq!(
            status(&s.conn, &at(OWNER, NOW + 2))
                .unwrap()
                .work_email
                .as_deref(),
            Some("someone-else@example.com")
        );
        send_link(
            &s.conn,
            &at(OWNER, NOW + 3),
            ORIGIN,
            "new@example.com",
            [2; CODE_BYTES],
        )
        .unwrap();
        // Until the new one is confirmed, the old one stands.
        assert!(is_confirmed(&s.conn, OWNER, "old@example.com").unwrap());
        confirm(&s.conn, &at(OWNER, NOW + 4), &sent_code(&s)).unwrap();
        assert_eq!(
            confirmed_email(&s.conn, OWNER).unwrap().as_deref(),
            Some("new@example.com")
        );
    }

    #[test]
    fn links_need_a_real_address_and_app_and_are_rate_limited() {
        let s = sample();
        assert!(send_link(&s.conn, &at(OWNER, NOW), ORIGIN, "not an email", CODE).is_err());
        assert!(send_link(
            &s.conn,
            &at(OWNER, NOW),
            "https://evil.example",
            "a@example.com",
            CODE
        )
        .is_err());
        assert!(matches!(
            send_link(
                &s.conn,
                &at(crate::access::ANONYMOUS, NOW),
                ORIGIN,
                "a@example.com",
                CODE
            ),
            Err(CoreError::Denied(_))
        ));
        for i in 0..MAX_LINKS_PER_DAY as u64 {
            send_link(&s.conn, &at(OWNER, NOW + i), ORIGIN, "a@example.com", CODE).unwrap();
        }
        assert!(send_link(&s.conn, &at(OWNER, NOW + 10), ORIGIN, "a@example.com", CODE).is_err());
        assert!(send_link(
            &s.conn,
            &at(OWNER, NOW + DAY_NS + 10),
            ORIGIN,
            "a@example.com",
            CODE
        )
        .is_ok());
    }
}
