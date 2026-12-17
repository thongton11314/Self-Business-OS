//! Moving a lost sign-in to a new device (#376, decision 0043).
//!
//! A person who loses the only device they sign in with gets a new Internet
//! Identity, which is a new principal with no access. The owner starts a move
//! for the old principal (with a fresh authenticator code): a one-time link
//! (`/move-sign-in#<code>`, 32 random bytes, only its SHA-256 kept) is emailed
//! to the person (confirmed email, else work email) and shown to the owner to
//! text or show as a QR code. Whoever opens it signed in with a sign-in that has
//! no access and no directory record takes over the old principal's grants (as
//! granted by the owner, so roles that always wait still wait 24 hours), its
//! directory link and its open tasks; every old grant is revoked.
//!
//! The new sign-in must prove the person's email (decision 0099): its fresh
//! Google, Apple or Microsoft email must be the person's confirmed or work
//! email. Otherwise the move is held until the starter, an owner or a Global
//! Admin lets that sign-in in with an authenticator code, so a forwarded link
//! can't hand someone's access to another person.
//!
//! Only the owner may start one, because the directory link carries the
//! person's own key for private details (the same rule as relinking). Owners
//! are never moved this way, and nobody moves themselves.

use crate::access::{self, GrantInput, Mode, Role};
use crate::mfa::{self, CODE_REQUIRED, SETUP_REQUIRED};
use crate::{
    audit, email, email_confirm, identity_link, invitations, mail_text, tasks, CoreError,
    CoreResult, Ctx,
};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// How long a move link works.
pub const LINK_TTL_NS: u64 = 24 * 60 * 60 * 1_000_000_000;
/// Random bytes in a code (64 hex characters).
pub const CODE_BYTES: usize = 32;

/// A move the owner just started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub link: String,
    pub expires_at_ns: u64,
    /// Where the link was emailed, if anywhere.
    pub emailed_to: Option<String>,
}

/// What the person's new sign-in now has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub organization: String,
    /// Grants made for the new sign-in.
    pub grants: u32,
    /// Grants that wait before they start (Admin).
    pub waiting: u32,
    /// The new sign-in didn't prove the person's email, so nothing moved yet:
    /// someone must let it in (0099).
    pub held: bool,
}

/// A move held for someone to let the new sign-in in (0099).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub id: i64,
    /// The person whose sign-in is moving.
    pub name: String,
    /// The new sign-in that opened the link.
    pub to: String,
    pub held_at_ns: u64,
    pub started_by: String,
}

/// How long a provider sign-in counts as fresh for proving the email.
const LINK_FRESH_NS: u64 = 60 * 60 * 1_000_000_000;

/// "abcde": the last five characters of a sign-in ID, as the app shows them.
pub fn ending(principal: &str) -> String {
    let flat: Vec<char> = principal.chars().filter(|c| *c != '-').collect();
    flat[flat.len().saturating_sub(5)..].iter().collect()
}

fn hash(code: &str) -> [u8; 32] {
    Sha256::digest(code.trim().to_ascii_lowercase().as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn root(conn: &Connection) -> CoreResult<i64> {
    crate::org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))
}

fn org_name(conn: &Connection) -> CoreResult<String> {
    Ok(conn
        .query_row(
            "SELECT name FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn name_of(conn: &Connection, principal: &str) -> CoreResult<String> {
    let name: Option<String> = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [principal],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name.unwrap_or_else(|| "The owner".into()))
}

/// A started, permanent, operate-mode Owner or Global Admin at the root (0086).
fn is_owner(conn: &Connection, who: &str, now_ns: u64) -> CoreResult<bool> {
    let root = root(conn)?;
    Ok(access::active_grants(conn, who, now_ns)?.iter().any(|g| {
        g.role.is_top() && g.node_id == root && g.mode == Mode::Operate && g.valid_to_ns.is_none()
    }))
}

/// Where to email the person: their confirmed email, else their work email.
fn email_of(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    if let Some(c) = email_confirm::confirmed_email(conn, principal)? {
        return Ok(Some(c));
    }
    Ok(conn
        .query_row(
            "SELECT work_email FROM person WHERE principal = ?1 AND work_email IS NOT NULL",
            [principal],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .filter(|e| !e.trim().is_empty()))
}

pub(crate) fn require_code(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    let st = mfa::status(conn, ctx)?;
    if !st.enrolled {
        return Err(CoreError::Denied(format!(
            "{SETUP_REQUIRED} moving someone's sign-in needs an authenticator app; set it up on Me"
        )));
    }
    if st.confirmed_until_ns.is_none() {
        return Err(CoreError::Denied(format!(
            "{CODE_REQUIRED} enter the code from your authenticator app"
        )));
    }
    Ok(())
}

/// The owner starts moving `from`'s access to a new device. `random` is fresh
/// randomness from the platform; `origin` is the app's address.
pub fn start(
    conn: &Connection,
    ctx: &Ctx,
    from: &str,
    origin: &str,
    random: [u8; CODE_BYTES],
) -> CoreResult<Started> {
    if !is_owner(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin moves someone's sign-in".into(),
        ));
    }
    require_code(conn, ctx)?;
    let origin = invitations::valid_origin(origin)?;
    if from == ctx.actor {
        return Err(CoreError::Invalid(
            "you can't move your own sign-in; use your Internet Identity recovery methods".into(),
        ));
    }
    let grants = access::current_and_future_grants(conn, from, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Invalid(
            "this sign-in has no access to move".into(),
        ));
    }
    if grants.iter().any(|g| g.role == Role::Owner) {
        return Err(CoreError::Invalid(
            "an owner isn't moved this way; owners use their Internet Identity recovery methods \
             or the hosting runbook"
                .into(),
        ));
    }
    // Only the newest link works.
    conn.execute(
        "UPDATE signin_move SET status = 'replaced', code_sha256 = NULL
         WHERE from_principal = ?1 AND status = 'open'",
        [from],
    )?;
    let code = hex(&random);
    let expires = ctx.now_ns.saturating_add(LINK_TTL_NS);
    conn.execute(
        "INSERT INTO signin_move
             (from_principal, code_sha256, created_by, created_at_ns, expires_at_ns, status)
         VALUES (?1, ?2, ?3, ?4, ?5, 'open')",
        (
            from,
            hash(&code).as_slice(),
            &ctx.actor,
            ctx.now_ns as i64,
            expires as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    let link = format!("{origin}/move-sign-in#{code}");
    let emailed_to = email_of(conn, from)?;
    if let Some(to) = &emailed_to {
        let lang = mail_text::lang_of(conn, from);
        let org = org_name(conn)?;
        let by = name_of(conn, &ctx.actor)?;
        email::enqueue(
            conn,
            ctx,
            "signin_move",
            to,
            &mail_text::t(lang, "move.subject", &[("org", &org)]),
            &mail_text::t(lang, "move.body", &[("by", &by), ("link", &link)]),
            None,
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.signin_move.start")
            .node(root(conn)?)
            .record(&format!("signin_move:{id}"))
            .after(from.as_bytes()),
    )?;
    Ok(Started {
        link,
        expires_at_ns: expires,
        emailed_to,
    })
}

/// Whether any move link can still be used (the cost filter lets the redeem
/// call through only then).
pub fn any_open(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM signin_move WHERE status = 'open' AND expires_at_ns > ?1)",
        [now_ns as i64],
        |r| r.get(0),
    )?)
}

/// The person, signed in on the new device, opens the link. A wrong code is
/// `Invalid`; the caller counts it toward the hourly limit.
pub fn redeem(conn: &Connection, ctx: &Ctx, code: &str) -> CoreResult<Moved> {
    if ctx.actor.is_empty() || ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in on your new device first".into()));
    }
    if invitations::failures(conn, &ctx.actor, ctx.now_ns)? >= invitations::MAX_FAILURES_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many tries with links; wait an hour and try again".into(),
        ));
    }
    let not_valid = || {
        CoreError::Invalid(
            "this link isn't valid; ask the owner for a new one and open the newest".into(),
        )
    };
    if code.trim().len() != CODE_BYTES * 2 {
        return Err(not_valid());
    }
    type Row = (i64, String, String, i64, Option<String>);
    let row: Option<Row> = conn
        .query_row(
            "SELECT id, from_principal, created_by, expires_at_ns, held_by FROM signin_move
             WHERE code_sha256 = ?1 AND status = 'open'",
            [hash(code).as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((id, from, by, expires, held_by)) = row else {
        return Err(not_valid());
    };
    match held_by {
        // Opening the link again while held: say the same.
        Some(h) if h == ctx.actor => {
            return Ok(Moved {
                organization: org_name(conn)?,
                grants: 0,
                waiting: 0,
                held: true,
            })
        }
        Some(_) => {
            return Err(CoreError::Invalid(
                "this link has already been used; ask the owner for a new one".into(),
            ))
        }
        None => {}
    }
    if ctx.now_ns >= expires as u64 {
        return Err(CoreError::Invalid(
            "this link has expired; ask the owner for a new one".into(),
        ));
    }
    if ctx.actor == from {
        return Err(CoreError::Invalid(
            "you're signed in with your old sign-in; sign in on the new device with a new one, \
             then open the link there"
                .into(),
        ));
    }
    if !access::current_and_future_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Invalid(
            "this sign-in already has access; open the link with the new sign-in you made on the \
             new device"
                .into(),
        ));
    }
    let linked: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM person WHERE principal = ?1)",
        [&ctx.actor],
        |r| r.get(0),
    )?;
    if linked {
        return Err(CoreError::Invalid(
            "this sign-in already belongs to someone in the directory".into(),
        ));
    }
    if !is_owner(conn, &by, ctx.now_ns)? {
        return Err(CoreError::Invalid(
            "the person who made this link is no longer the owner or a Global Admin; ask the owner for a new one"
                .into(),
        ));
    }
    if !proves_email(conn, &from, &ctx.actor, ctx.now_ns)? {
        hold(conn, ctx, id, &from, &by)?;
        return Ok(Moved {
            organization: org_name(conn)?,
            grants: 0,
            waiting: 0,
            held: true,
        });
    }
    finish(conn, ctx, id, &from, &by, &ctx.actor)
}

/// Whether `to` just signed in with a provider whose verified email is the
/// confirmed or work email of the person behind `from` (0099).
fn proves_email(conn: &Connection, from: &str, to: &str, now_ns: u64) -> CoreResult<bool> {
    let Some(link) = identity_link::current(conn, to)?
        .filter(|l| l.verified_at_ns.saturating_add(LINK_FRESH_NS) >= now_ns)
    else {
        return Ok(false);
    };
    let work: Option<String> = conn
        .query_row(
            "SELECT work_email FROM person WHERE principal = ?1",
            [from],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok([email_confirm::confirmed_email(conn, from)?, work]
        .into_iter()
        .flatten()
        .any(|e| identity_link::same_email(&e, &link.email)))
}

/// Holds the move for `ctx.actor` and gives the starter a task and an email.
fn hold(conn: &Connection, ctx: &Ctx, id: i64, from: &str, by: &str) -> CoreResult<()> {
    conn.execute(
        "UPDATE signin_move SET held_by = ?2, held_at_ns = ?3 WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64),
    )?;
    let who = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [from],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| "someone".into());
    let title = format!(
        "Let in {who}'s new sign-in: check with them it ends in {}",
        ending(&ctx.actor)
    );
    let system = Ctx {
        actor: audit::SYSTEM_ACTOR.into(),
        now_ns: ctx.now_ns,
    };
    tasks::assign(
        conn,
        &system,
        by,
        &title,
        &format!("signin_move:{id}"),
        Some(root(conn)?),
        None,
    )?;
    if let Some(to) = email_confirm::confirmed_email(conn, by)? {
        email::enqueue(
            conn,
            ctx,
            "signin_move",
            &to,
            "A moved sign-in is waiting for you",
            &format!(
                "A new sign-in opened the move link for {who}, but it didn't prove their email, so \
                 nothing has moved. Check with {who} that their new sign-in ends in {}, then let it \
                 in on Settings, Access. If it isn't theirs, start a new move instead.",
                ending(&ctx.actor)
            ),
            None,
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.signin_move.hold")
            .node(root(conn)?)
            .record(&format!("signin_move:{id}"))
            .after(format!("{from}|{}", ctx.actor).as_bytes()),
    )?;
    Ok(())
}

/// Moves held for someone to let in, newest first. Owners and Global Admins.
pub fn held(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Held>> {
    if !is_owner(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin moves someone's sign-in".into(),
        ));
    }
    let mut st = conn.prepare(
        "SELECT id, from_principal, held_by, held_at_ns, created_by FROM signin_move
         WHERE status = 'open' AND held_by IS NOT NULL ORDER BY held_at_ns DESC",
    )?;
    let rows: Vec<(i64, String, String, i64, String)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, from, to, at, by) in rows {
        out.push(Held {
            id,
            name: conn
                .query_row(
                    "SELECT display_name FROM person WHERE principal = ?1",
                    [&from],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_else(|| from.clone()),
            to,
            held_at_ns: at as u64,
            started_by: name_of(conn, &by)?,
        });
    }
    Ok(out)
}

/// Lets in the new sign-in a held move waits on (0099): an owner or Global
/// Admin with a fresh code, never the person moving or the held sign-in.
pub fn let_in(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Moved> {
    if !is_owner(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin moves someone's sign-in".into(),
        ));
    }
    require_code(conn, ctx)?;
    let row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT from_principal, held_by FROM signin_move WHERE id = ?1 AND status = 'open'",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((from, Some(to))) = row else {
        return Err(CoreError::Invalid(
            "this move isn't waiting to be let in; start a new one".into(),
        ));
    };
    if ctx.actor == to || ctx.actor == from {
        return Err(CoreError::Denied("someone else must let you in".into()));
    }
    if !access::current_and_future_grants(conn, &to, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Invalid(
            "that sign-in has access now; start a new move".into(),
        ));
    }
    let linked: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM person WHERE principal = ?1)",
        [&to],
        |r| r.get(0),
    )?;
    if linked {
        return Err(CoreError::Invalid(
            "that sign-in already belongs to someone in the directory".into(),
        ));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.signin_move.let_in")
            .node(root(conn)?)
            .record(&format!("signin_move:{id}"))
            .after(format!("{from}|{to}").as_bytes()),
    )?;
    let moved = finish(conn, ctx, id, &from, &ctx.actor, &to)?;
    tasks::finish_record(conn, ctx, &format!("signin_move:{id}"))?;
    Ok(moved)
}

/// Moves `from`'s access, directory link and open tasks to `to`.
fn finish(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    from: &str,
    by: &str,
    to: &str,
) -> CoreResult<Moved> {
    // Grants are made and revoked by the owner who started the move (or let it
    // in), under the usual rules: Admin still waits 24 hours.
    let owner = Ctx {
        actor: by.to_string(),
        now_ns: ctx.now_ns,
    };
    let old = access::current_and_future_grants(conn, from, ctx.now_ns)?;
    if old.is_empty() {
        return Err(CoreError::Invalid(
            "there is no access left to move; ask the owner to invite you".into(),
        ));
    }
    let mut waiting = 0;
    for g in &old {
        let gid = access::grant_unchecked_admin(
            conn,
            &owner,
            &GrantInput {
                principal: to.to_string(),
                role: g.role,
                node_id: g.node_id,
                mode: g.mode,
                valid_from_ns: (g.valid_from_ns > ctx.now_ns).then_some(g.valid_from_ns),
                valid_to_ns: g.valid_to_ns,
                custom_role_id: g.custom_role_id,
            },
        )?;
        let from_ns: i64 = conn.query_row(
            "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
            [gid],
            |r| r.get(0),
        )?;
        if from_ns as u64 > ctx.now_ns {
            waiting += 1;
        }
        access::revoke_moved(conn, &owner, g.id)?;
    }
    conn.execute(
        "UPDATE person SET principal = ?2, updated_by = ?3, updated_at_ns = ?4 WHERE principal = ?1",
        (from, to, by, ctx.now_ns as i64),
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO user_pref (principal, language, theme, time_zone, updated_at_ns)
         SELECT ?2, language, theme, time_zone, ?3 FROM user_pref WHERE principal = ?1",
        (from, to, ctx.now_ns as i64),
    )?;
    conn.execute(
        "UPDATE task SET assignee = ?2 WHERE assignee = ?1 AND done_at_ns IS NULL",
        (from, to),
    )?;
    conn.execute(
        "UPDATE signin_move SET status = 'done', code_sha256 = NULL, to_principal = ?2,
             done_at_ns = ?3
         WHERE id = ?1",
        (id, to, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.signin_move.done")
            .node(root(conn)?)
            .record(&format!("signin_move:{id}"))
            .after(format!("{from}|{to}").as_bytes()),
    )?;
    let org = org_name(conn)?;
    let lang = mail_text::lang_of(conn, to);
    let subject = mail_text::t(lang, "move.done.subject", &[]);
    let text = mail_text::t(lang, "move.done.body", &[("org", &org)]);
    let mut sent: Vec<String> = Vec::new();
    for addr in [email_of(conn, from)?, email::owner_address(conn)?]
        .into_iter()
        .flatten()
    {
        if !sent.contains(&addr) {
            email::enqueue(conn, ctx, "signin_move", &addr, &subject, &text, None)?;
            sent.push(addr);
        }
    }
    Ok(Moved {
        organization: org,
        grants: old.len() as u32,
        waiting,
        held: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    const ORIGIN: &str = "https://app.icp0.io";
    const NEW: &str = "new-device-principal";
    const CODE: [u8; CODE_BYTES] = [3; CODE_BYTES];

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: now,
        }
    }

    /// Sets up an authenticator for `who` and confirms a code at `now`.
    fn code_ok(s: &Sample, who: &str, now: u64) {
        let secret = [9u8; mfa::SECRET_LEN];
        let code = |t: u64| format!("{:06}", mfa::hotp(&secret, t / 1_000_000_000 / 30));
        if !mfa::status(&s.conn, &at(who, now)).unwrap().enrolled {
            mfa::enroll(&s.conn, &at(who, now), &secret, &code(now)).unwrap();
        }
        let later = now + 31 * 1_000_000_000;
        assert!(mfa::confirm(&s.conn, &at(who, later), &code(later)).unwrap());
    }

    fn roles(s: &Sample, who: &str, now: u64) -> Vec<(Role, i64)> {
        let mut v: Vec<_> = access::current_and_future_grants(&s.conn, who, now)
            .unwrap()
            .into_iter()
            .map(|g| (g.role, g.node_id))
            .collect();
        v.sort_by_key(|(r, n)| (r.key(), *n));
        v
    }

    /// `who` just signed in with Google as `email`.
    fn proves(s: &Sample, who: &str, email: &str, now: u64) {
        identity_link::record(
            &s.conn,
            &at(who, now),
            identity_link::Provider::Google,
            email,
        )
        .unwrap();
    }

    fn started(s: &Sample, from: &str) -> (String, u64) {
        code_ok(s, OWNER, NOW);
        let t = NOW + 60_000_000_000;
        let st = start(&s.conn, &at(OWNER, t), from, ORIGIN, CODE).unwrap();
        let code = st.link.rsplit('#').next().unwrap().to_string();
        (code, t)
    }

    #[test]
    fn a_move_hands_the_grants_and_directory_record_to_the_new_sign_in() {
        let s = sample();
        s.conn
            .execute(
                "INSERT INTO person (display_name, work_email, principal, updated_by, updated_at_ns)
                 VALUES ('Sam', 'sam@example.com', ?1, 'test', 0)",
                [STAFF],
            )
            .unwrap();
        let before = roles(&s, STAFF, NOW);
        assert!(!before.is_empty());
        let (code, t) = started(&s, STAFF);
        // The person is emailed the link.
        let (to, body): (String, String) = s
            .conn
            .query_row(
                "SELECT to_addr, body_text FROM email_outbox WHERE kind = 'signin_move'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(to, "sam@example.com");
        assert!(body.contains(&format!("/move-sign-in#{code}")));

        proves(&s, NEW, "Sam@Example.com", t + 1);
        let moved = redeem(&s.conn, &at(NEW, t + 1), &code).unwrap();
        assert!(!moved.held, "the work email matches, so it moves at once");
        assert_eq!(moved.grants as usize, before.len());
        assert_eq!(roles(&s, NEW, t + 1), before);
        assert!(
            roles(&s, STAFF, t + 1).is_empty(),
            "the old sign-in loses all access"
        );
        let linked: String = s
            .conn
            .query_row(
                "SELECT principal FROM person WHERE display_name = 'Sam'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(linked, NEW);
        // Used up.
        assert!(redeem(&s.conn, &at("another", t + 2), &code).is_err());
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action LIKE 'access.signin_move.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 2);
    }

    #[test]
    fn only_the_owner_starts_one_with_a_code_and_never_for_an_owner_or_themselves() {
        let s = sample();
        assert!(matches!(
            start(&s.conn, &at(ADMIN, NOW), STAFF, ORIGIN, CODE),
            Err(CoreError::Denied(_))
        ));
        let e = start(&s.conn, &at(OWNER, NOW), STAFF, ORIGIN, CODE).unwrap_err();
        assert!(
            matches!(&e, CoreError::Denied(m) if m.starts_with(SETUP_REQUIRED)),
            "{e:?}"
        );
        code_ok(&s, OWNER, NOW);
        let t = NOW + 60_000_000_000;
        assert!(start(&s.conn, &at(OWNER, t), OWNER, ORIGIN, CODE).is_err());
        assert!(start(&s.conn, &at(OWNER, t), "nobody", ORIGIN, CODE).is_err());
        assert!(start(&s.conn, &at(OWNER, t), STAFF, "https://evil.example", CODE).is_err());
    }

    #[test]
    fn a_sign_in_with_access_or_the_old_one_cant_take_it() {
        let s = sample();
        let (code, t) = started(&s, STAFF);
        assert!(matches!(
            redeem(&s.conn, &at(MANAGER, t), &code),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            redeem(&s.conn, &at(STAFF, t), &code),
            Err(CoreError::Invalid(_))
        ));
        assert!(
            redeem(&s.conn, &at(NEW, t + LINK_TTL_NS), &code).is_err(),
            "expired"
        );
        assert!(redeem(&s.conn, &at(NEW, t), &"0".repeat(64)).is_err());
    }

    #[test]
    fn a_new_link_replaces_the_old_one() {
        let s = sample();
        let (first, t) = started(&s, STAFF);
        let st = start(&s.conn, &at(OWNER, t + 1), STAFF, ORIGIN, [4; CODE_BYTES]).unwrap();
        let second = st.link.rsplit('#').next().unwrap().to_string();
        assert!(redeem(&s.conn, &at(NEW, t + 2), &first).is_err());
        redeem(&s.conn, &at(NEW, t + 2), &second).unwrap();
    }

    #[test]
    fn an_admin_moved_still_waits_24_hours() {
        let s = sample();
        email_confirm::confirm_for_test(&s.conn, ADMIN, "ada@example.com");
        let (code, t) = started(&s, ADMIN);
        proves(&s, NEW, "ada@example.com", t);
        let moved = redeem(&s.conn, &at(NEW, t), &code).unwrap();
        assert!(moved.waiting >= 1);
        assert!(access::active_grants(&s.conn, NEW, t)
            .unwrap()
            .iter()
            .all(|g| g.role != Role::Admin));
        assert!(
            access::active_grants(&s.conn, NEW, t + access::HIGH_RISK_DELAY_NS)
                .unwrap()
                .iter()
                .any(|g| g.role == Role::Admin)
        );
    }

    /// 0099: a sign-in that doesn't prove the person's email is held until
    /// someone else lets it in with a code; a third sign-in can't take it.
    #[test]
    fn a_sign_in_without_the_persons_email_waits_to_be_let_in() {
        let s = sample();
        s.conn
            .execute(
                "INSERT INTO person (display_name, work_email, principal, updated_by, updated_at_ns)
                 VALUES ('Sam', 'sam@example.com', ?1, 'test', 0)",
                [STAFF],
            )
            .unwrap();
        let before = roles(&s, STAFF, NOW);
        let (code, t) = started(&s, STAFF);
        // Another Google account: held, nothing moves.
        proves(&s, NEW, "someone.else@example.com", t + 1);
        let held = redeem(&s.conn, &at(NEW, t + 1), &code).unwrap();
        assert!(held.held);
        assert!(roles(&s, NEW, t + 1).is_empty());
        assert_eq!(roles(&s, STAFF, t + 1), before);
        // Opening it again says the same; a third sign-in is refused.
        assert!(redeem(&s.conn, &at(NEW, t + 2), &code).unwrap().held);
        assert!(redeem(&s.conn, &at("third", t + 2), &code).is_err());
        // The starter has a task naming the sign-in's ending.
        let task: String = s
            .conn
            .query_row(
                "SELECT title FROM task WHERE assignee = ?1 AND record = 'signin_move:1'",
                [OWNER],
                |r| r.get(0),
            )
            .unwrap();
        assert!(task.contains(&ending(NEW)), "{task}");
        let list = held_list(&s, t + 3);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].to, NEW);
        // The held sign-in and the old one can't let themselves in; a manager can't.
        assert!(let_in(&s.conn, &at(NEW, t + 3), 1).is_err());
        assert!(let_in(&s.conn, &at(MANAGER, t + 3), 1).is_err());
        // The owner, with a fresh code, lets it in.
        let moved = let_in(&s.conn, &at(OWNER, t + 3), 1).unwrap();
        assert!(!moved.held);
        assert_eq!(roles(&s, NEW, t + 3), before);
        assert!(roles(&s, STAFF, t + 3).is_empty());
        assert!(held_list(&s, t + 4).is_empty());
        assert!(let_in(&s.conn, &at(OWNER, t + 4), 1).is_err(), "only once");
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action IN
                     ('access.signin_move.hold', 'access.signin_move.let_in')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 2);
    }

    #[test]
    fn letting_in_needs_a_fresh_code_and_a_stale_provider_sign_in_is_held() {
        let s = sample();
        email_confirm::confirm_for_test(&s.conn, STAFF, "sam@example.com");
        let (code, t) = started(&s, STAFF);
        // The right email, but from a sign-in over an hour old: held.
        proves(&s, NEW, "sam@example.com", t);
        let later = t + 2 * 60 * 60 * 1_000_000_000;
        assert!(redeem(&s.conn, &at(NEW, later), &code).unwrap().held);
        // By then the owner's code is no longer fresh.
        let late = later + 1;
        let e = let_in(&s.conn, &at(OWNER, late), 1).unwrap_err();
        assert!(
            matches!(&e, CoreError::Denied(m) if m.starts_with(CODE_REQUIRED)),
            "{e:?}"
        );
    }

    fn held_list(s: &Sample, now: u64) -> Vec<Held> {
        held(&s.conn, &at(OWNER, now)).unwrap()
    }
}
