//! Staff invitations by email link or QR code (#71; design "Sign-in" linking,
//! "Joining the team"; decisions 0003 #6 and #9).
//!
//! An invite holds the role, place, mode and optional end date of the grant it
//! becomes. You can only invite into what you could grant yourself (the
//! delegation rule in `access`). The code is 32 random bytes from the platform;
//! only its SHA-256 is stored, and the link carries it in the fragment
//! (`/join#<code>`) so it never reaches a server log. When the address is a
//! well-known Google, Apple or Microsoft mailbox, the fragment also names that
//! provider (`/join#<code>.google`) so the join page can offer the matching
//! one-tap button first (#393); it's a hint for the screen, never checked. The first sign-in that
//! presents it redeems it, once, within 7 days: the grant is made by the inviter
//! (so the inviter must still hold that right), the invite is used up and both
//! steps are audited. Admin and Owner invites email the owner when created, and
//! the grant they become waits 24 hours like any Admin grant (#75).
//!
//! An invite can ask for approval first: someone else with the right to grant it
//! approves (never the person who created it), and only then is a code made and
//! the email sent.

use crate::access::{self, cap, GrantInput, Mode, Role, ANONYMOUS};
use crate::{audit, email, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// How long an invite works.
pub const INVITE_TTL_NS: u64 = 7 * 24 * 60 * 60 * 1_000_000_000;
/// Random bytes in a code (shown as 64 hex characters).
pub const CODE_BYTES: usize = 32;
/// Failed redemptions a caller may make in an hour.
pub const MAX_FAILURES_PER_HOUR: i64 = 10;
const HOUR_NS: u64 = 60 * 60 * 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    AwaitingApproval,
    Open,
    Redeemed,
    Revoked,
    /// Open or awaiting approval, but past its expiry (computed, not stored).
    Expired,
}

impl Status {
    fn from_row(s: &str, expires_at_ns: u64, now_ns: u64) -> Status {
        match s {
            "redeemed" => Status::Redeemed,
            "revoked" => Status::Revoked,
            _ if expires_at_ns <= now_ns => Status::Expired,
            "awaiting_approval" => Status::AwaitingApproval,
            _ => Status::Open,
        }
    }
}

/// Whether the invitation email went out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmailState {
    Queued,
    Sent,
    Failed,
}

#[derive(Clone, Debug)]
pub struct InviteInput {
    pub email: Option<String>,
    pub role: Role,
    pub node_id: i64,
    pub mode: Mode,
    pub grant_valid_to_ns: Option<u64>,
    pub needs_approval: bool,
    /// The app's address, for the link (for example https://<frontend>.icp0.io).
    pub app_origin: String,
    /// The invitation email's language (#274).
    pub language: crate::mail_text::Lang,
}

/// An invite as the inviter's list shows it. Never the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub id: i64,
    pub email: Option<String>,
    pub role: Role,
    pub node_id: i64,
    pub mode: Mode,
    pub grant_valid_to_ns: Option<u64>,
    pub status: Status,
    pub expires_at_ns: u64,
    pub created_by: String,
    pub created_at_ns: u64,
    pub approved_by: Option<String>,
    pub redeemed_by: Option<String>,
    pub redeemed_at_ns: Option<u64>,
    pub email_state: Option<EmailState>,
}

/// What creating or approving an invite gives back: the code and link once, to
/// show as a QR code. `None` while it waits for approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issued {
    pub id: i64,
    pub status: Status,
    pub code: Option<String>,
    pub link: Option<String>,
    pub expires_at_ns: u64,
    pub emailed: bool,
}

/// What the person who joined gets back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub role: Role,
    pub node_id: i64,
    pub place: String,
    pub organization: String,
    pub grant_id: i64,
    pub starts_at_ns: u64,
}

fn hash(code: &str) -> [u8; 32] {
    Sha256::digest(code.trim().to_ascii_lowercase().as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Role names as people read them.
pub fn role_label(r: Role) -> &'static str {
    match r {
        Role::Owner => "Owner",
        Role::Admin => "Admin",
        Role::FinanceController => "Finance controller",
        Role::Accountant => "Accountant",
        Role::HrManager => "HR manager",
        Role::LocationManager => "Location manager",
        Role::Staff => "Staff",
        Role::Cpa => "CPA",
    }
}

/// The role's name in the email catalog (`role.<Name>`).
fn role_key_name(r: Role) -> &'static str {
    match r {
        Role::Owner => "Owner",
        Role::Admin => "Admin",
        Role::FinanceController => "FinanceController",
        Role::Accountant => "Accountant",
        Role::HrManager => "HrManager",
        Role::LocationManager => "LocationManager",
        Role::Staff => "Staff",
        Role::Cpa => "Cpa",
    }
}

fn high_risk(r: Role) -> bool {
    matches!(r, Role::Owner | Role::Admin)
}

thread_local! {
    /// This install's own app addresses, set by the canister at install and
    /// upgrade (#193). `None` outside a canister (unit tests): any ICP address.
    static APP_ORIGINS: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Sets this install's app addresses (its frontend canister's `icp0.io` and
/// `ic0.app` addresses, later a custom domain). An empty list means no frontend
/// is known (a local replica): only local development addresses pass.
pub fn set_app_origins(origins: Vec<String>) {
    APP_ORIGINS.with(|o| *o.borrow_mut() = Some(origins));
}

/// Checks the app address an emailed link points to. In a canister it must be
/// one of this install's own addresses (#193), so a link code can't be sent to
/// someone else's site; with no frontend known, only a local development server.
pub fn valid_origin(origin: &str) -> CoreResult<String> {
    let o = origin.trim().trim_end_matches('/');
    let bad = || CoreError::Invalid("the app address for the invite link is not recognized".into());
    let pinned = APP_ORIGINS.with(|a| a.borrow().clone());
    if let Some(list) = pinned.filter(|l| !l.is_empty()) {
        return if list.iter().any(|a| a == o) {
            Ok(o.to_string())
        } else {
            Err(bad())
        };
    }
    let local_only = APP_ORIGINS.with(|a| a.borrow().is_some());
    if let Some(host) = o.strip_prefix("https://") {
        if local_only && !host.ends_with(".localhost") {
            return Err(bad());
        }
        let ok_chars = host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
        let ok_suffix = [".icp0.io", ".ic0.app", ".localhost"]
            .iter()
            .any(|s| host.ends_with(s) && host.len() > s.len());
        if ok_chars && ok_suffix && !host.contains("..") {
            return Ok(o.to_string());
        }
        return Err(bad());
    }
    for local in ["http://localhost:", "http://127.0.0.1:"] {
        if let Some(port) = o.strip_prefix(local) {
            if !port.is_empty() && port.len() <= 5 && port.chars().all(|c| c.is_ascii_digit()) {
                return Ok(o.to_string());
            }
        }
    }
    Err(bad())
}

fn names(conn: &Connection, node_id: i64) -> CoreResult<(String, String)> {
    let place: String = conn
        .query_row("SELECT name FROM node WHERE id = ?1", [node_id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("place {node_id}")))?;
    let org: String = conn
        .query_row(
            "SELECT name FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    Ok((place, org))
}

/// Checks the caller may hand out this role at this place.
fn check_rights(conn: &Connection, ctx: &Ctx, role: Role, node_id: i64) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ACCESS_GRANT, node_id)?;
    access::check_delegation(conn, ctx, role, node_id)
}

/// The sign-in button an address most likely belongs to, from its domain:
/// only personal mailboxes whose provider is certain. Work domains get none,
/// since they could be on any provider.
pub fn sign_in_hint(email: &str) -> Option<&'static str> {
    let domain = email.trim().rsplit_once('@')?.1.to_ascii_lowercase();
    match domain.as_str() {
        "gmail.com" | "googlemail.com" => Some("google"),
        "icloud.com" | "me.com" | "mac.com" => Some("apple"),
        "outlook.com" | "hotmail.com" | "live.com" | "msn.com" => Some("microsoft"),
        _ => None,
    }
}

/// Makes the code live, and queues the email if there is an address.
fn issue(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    random: [u8; CODE_BYTES],
    origin: &str,
) -> CoreResult<Issued> {
    let (email_to, role, node_id, language): (Option<String>, String, i64, String) = conn
        .query_row(
            "SELECT email, role, node_id, language FROM staff_invite WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let lang = crate::mail_text::Lang::from_key(&language);
    let role = Role::from_key(&role).ok_or_else(|| CoreError::Db("bad role".into()))?;
    let code = hex(&random);
    let link = match email_to.as_deref().and_then(sign_in_hint) {
        Some(way) => format!("{origin}/join#{code}.{way}"),
        None => format!("{origin}/join#{code}"),
    };
    let expires_at_ns = ctx.now_ns.saturating_add(INVITE_TTL_NS);
    conn.execute(
        "UPDATE staff_invite SET code_sha256 = ?2, status = 'open', expires_at_ns = ?3 WHERE id = ?1",
        (id, hash(&code).as_slice(), expires_at_ns as i64),
    )?;
    let mut emailed = false;
    if let Some(to) = email_to {
        let (place, org) = names(conn, node_id)?;
        let role_text = crate::mail_text::t(lang, &format!("role.{}", role_key_name(role)), &[]);
        let text = crate::mail_text::t(
            lang,
            "invite.body",
            &[
                ("org", &org),
                ("role", &role_text),
                ("place", &place),
                ("link", &link),
            ],
        );
        let email_id = email::enqueue(
            conn,
            ctx,
            "invitation",
            &to,
            &crate::mail_text::t(lang, "invite.subject", &[("org", &org)]),
            &text,
            None,
        )?;
        conn.execute(
            "UPDATE staff_invite SET email_id = ?2 WHERE id = ?1",
            (id, email_id),
        )?;
        emailed = true;
    }
    Ok(Issued {
        id,
        status: Status::Open,
        code: Some(code),
        link: Some(link),
        expires_at_ns,
        emailed,
    })
}

/// Creates an invite. `random` is fresh randomness from the platform. Returns the
/// code and link once (for the QR code), unless it waits for approval.
pub fn create(
    conn: &Connection,
    ctx: &Ctx,
    input: &InviteInput,
    random: [u8; CODE_BYTES],
) -> CoreResult<Issued> {
    check_rights(conn, ctx, input.role, input.node_id)?;
    access::validate_grant(
        conn,
        &GrantInput {
            custom_role_id: None,
            principal: "invitee".into(),
            role: input.role,
            node_id: input.node_id,
            mode: input.mode,
            valid_from_ns: None,
            valid_to_ns: input.grant_valid_to_ns,
        },
        ctx.now_ns,
    )?;
    let origin = valid_origin(&input.app_origin)?;
    let email_to = input
        .email
        .as_deref()
        .filter(|e| !e.trim().is_empty())
        .map(email::valid_address)
        .transpose()?;
    // Inviting the same person to the same role and place again replaces the
    // earlier invite, so only the newest link works.
    let mut replaced = 0;
    if let Some(e) = &email_to {
        replaced = conn.execute(
            "UPDATE staff_invite SET status = 'revoked', revoked_by = ?1, revoked_at_ns = ?2
             WHERE email = ?3 AND role = ?4 AND node_id = ?5
               AND status IN ('open', 'awaiting_approval')",
            (
                &ctx.actor,
                ctx.now_ns as i64,
                e,
                input.role.key(),
                input.node_id,
            ),
        )?;
    }
    let expires_at_ns = ctx.now_ns.saturating_add(INVITE_TTL_NS);
    conn.execute(
        "INSERT INTO staff_invite
             (email, role, node_id, mode, grant_valid_to_ns, status, expires_at_ns, created_by, created_at_ns, language)
         VALUES (?1, ?2, ?3, ?4, ?5, 'awaiting_approval', ?6, ?7, ?8, ?9)",
        (
            &email_to,
            input.role.key(),
            input.node_id,
            input.mode.key(),
            input.grant_valid_to_ns.map(|t| t as i64),
            expires_at_ns as i64,
            &ctx.actor,
            ctx.now_ns as i64,
            input.language.key(),
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.create")
            .node(input.node_id)
            .record(&format!("staff_invite:{id}"))
            .after(
                format!(
                    "{:?}|{}|{}|{}|{:?}|approval:{}|replaced:{replaced}",
                    email_to,
                    input.role.key(),
                    input.node_id,
                    input.mode.key(),
                    input.grant_valid_to_ns,
                    input.needs_approval
                )
                .as_bytes(),
            ),
    )?;
    let (place, _) = names(conn, input.node_id)?;
    if high_risk(input.role) {
        email::notify_owner(
            conn,
            ctx,
            &format!("{} invite created", role_label(input.role)),
            &format!(
                "{} created an invite for the {} role at {place}. When it is accepted, the access \
                 starts after 24 hours. If you didn't expect this, revoke it in Admin, Invitations.",
                ctx.actor,
                role_label(input.role)
            ),
        )?;
    }
    if input.needs_approval {
        email::notify_owner(
            conn,
            ctx,
            "An invite is waiting for approval",
            &format!(
                "{} asked to invite someone as {} at {place}. Approve or revoke it in Admin, Invitations.",
                ctx.actor,
                role_label(input.role)
            ),
        )?;
        return Ok(Issued {
            id,
            status: Status::AwaitingApproval,
            code: None,
            link: None,
            expires_at_ns,
            emailed: false,
        });
    }
    issue(conn, ctx, id, random, &origin)
}

struct Row {
    role: Role,
    node_id: i64,
    status: Status,
    created_by: String,
}

fn load(conn: &Connection, id: i64, now_ns: u64) -> CoreResult<Row> {
    conn.query_row(
        "SELECT role, node_id, status, expires_at_ns, created_by FROM staff_invite WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        },
    )
    .optional()?
    .and_then(|(role, node_id, status, exp, created_by)| {
        Some(Row {
            role: Role::from_key(&role)?,
            node_id,
            status: Status::from_row(&status, exp as u64, now_ns),
            created_by,
        })
    })
    .ok_or_else(|| CoreError::NotFound(format!("invite {id}")))
}

/// Approves an invite that asked for it. Someone other than its creator, with
/// the right to grant that role there. Returns the code and link once.
pub fn approve(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    random: [u8; CODE_BYTES],
    app_origin: &str,
) -> CoreResult<Issued> {
    let row = load(conn, id, ctx.now_ns)?;
    check_rights(conn, ctx, row.role, row.node_id)?;
    if row.created_by == ctx.actor {
        return Err(CoreError::Denied(
            "someone other than the person who created an invite must approve it".into(),
        ));
    }
    if row.status != Status::AwaitingApproval {
        return Err(CoreError::Invalid(
            "this invite isn't waiting for approval".into(),
        ));
    }
    let origin = valid_origin(app_origin)?;
    conn.execute(
        "UPDATE staff_invite SET approved_by = ?2, approved_at_ns = ?3 WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.approve")
            .node(row.node_id)
            .record(&format!("staff_invite:{id}")),
    )?;
    issue(conn, ctx, id, random, &origin)
}

/// Cancels an invite before it is used. Needs the right to grant that role there.
pub fn revoke(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let row = load(conn, id, ctx.now_ns)?;
    check_rights(conn, ctx, row.role, row.node_id)?;
    if !matches!(
        row.status,
        Status::Open | Status::AwaitingApproval | Status::Expired
    ) {
        return Err(CoreError::Invalid(
            "this invite was already used or cancelled".into(),
        ));
    }
    conn.execute(
        "UPDATE staff_invite SET status = 'revoked', revoked_by = ?2, revoked_at_ns = ?3 WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.revoke")
            .node(row.node_id)
            .record(&format!("staff_invite:{id}")),
    )?;
    Ok(())
}

/// Invites at a place and everything under it, newest first (the last 100).
pub fn list(conn: &Connection, ctx: &Ctx, node_id: i64) -> CoreResult<Vec<Invite>> {
    access::authorize(conn, ctx, cap::ACCESS_READ, node_id)?;
    let mut s = conn.prepare(
        "WITH RECURSIVE under(id) AS (
             SELECT ?1 UNION ALL SELECT n.id FROM node n JOIN under u ON n.parent_id = u.id
         )
         SELECT i.id, i.email, i.role, i.node_id, i.mode, i.grant_valid_to_ns, i.status,
                i.expires_at_ns, i.created_by, i.created_at_ns, i.approved_by, i.redeemed_by,
                i.redeemed_at_ns, e.status
         FROM staff_invite i LEFT JOIN email_outbox e ON e.id = i.email_id
         WHERE i.node_id IN (SELECT id FROM under)
         ORDER BY i.id DESC LIMIT 100",
    )?;
    let rows = s.query_map([node_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, i64>(9)?,
            r.get::<_, Option<String>>(10)?,
            r.get::<_, Option<String>>(11)?,
            r.get::<_, Option<i64>>(12)?,
            r.get::<_, Option<String>>(13)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, email, role, node, mode, to, status, exp, by, at, appr, red_by, red_at, est) =
            row?;
        let (Some(role), Some(mode)) = (Role::from_key(&role), Mode::from_key(&mode)) else {
            continue;
        };
        out.push(Invite {
            id,
            email,
            role,
            node_id: node,
            mode,
            grant_valid_to_ns: to.map(|t| t as u64),
            status: Status::from_row(&status, exp as u64, ctx.now_ns),
            expires_at_ns: exp as u64,
            created_by: by,
            created_at_ns: at as u64,
            approved_by: appr,
            redeemed_by: red_by,
            redeemed_at_ns: red_at.map(|t| t as u64),
            email_state: est.as_deref().map(|s| match s {
                "sent" => EmailState::Sent,
                "failed" => EmailState::Failed,
                _ => EmailState::Queued,
            }),
        });
    }
    Ok(out)
}

/// True while some invite can be redeemed (lets the cost filter drop redemption
/// calls when there is nothing to redeem).
pub fn is_open(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM staff_invite WHERE status = 'open' AND expires_at_ns > ?1",
        [now_ns as i64],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// True once any invite was ever made (the cost filter's test for redemptions).
pub fn any(conn: &Connection) -> CoreResult<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM staff_invite LIMIT 1", [], |_| Ok(()))
        .optional()?
        .is_some())
}

pub(crate) fn failures(conn: &Connection, principal: &str, now_ns: u64) -> CoreResult<i64> {
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT window_start_ns, failures FROM invite_attempt WHERE principal = ?1",
            [principal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((start, n)) if (start as u64).saturating_add(HOUR_NS) > now_ns => n,
        _ => 0,
    })
}

/// Counts a failed redemption. Call it after the failed transaction rolled back.
pub fn record_failure(conn: &Connection, principal: &str, now_ns: u64) -> CoreResult<()> {
    let current = failures(conn, principal, now_ns)?;
    if current == 0 {
        conn.execute(
            "INSERT INTO invite_attempt (principal, window_start_ns, failures) VALUES (?1, ?2, 1)
             ON CONFLICT (principal) DO UPDATE SET window_start_ns = ?2, failures = 1",
            (principal, now_ns as i64),
        )?;
    } else {
        conn.execute(
            "UPDATE invite_attempt SET failures = failures + 1 WHERE principal = ?1",
            [principal],
        )?;
    }
    Ok(())
}

/// id, role, node, mode, grant end, status, expiry, creator, approver, redeemer, grant.
type RedeemRow = (
    i64,
    String,
    i64,
    String,
    Option<i64>,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

/// Accepts an invite: the caller gets the grant it describes. Every message is
/// safe to show; the code itself is 256 random bits, so saying why a known code
/// can't be used tells a guesser nothing.
pub fn redeem(conn: &Connection, ctx: &Ctx, code: &str) -> CoreResult<Joined> {
    if ctx.actor.is_empty() || ctx.actor == ANONYMOUS {
        return Err(CoreError::Denied("sign in to accept the invite".into()));
    }
    if failures(conn, &ctx.actor, ctx.now_ns)? >= MAX_FAILURES_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many tries with invite links; wait an hour and try again".into(),
        ));
    }
    let not_valid = || {
        CoreError::Invalid("this invite link isn't valid; check you opened the whole link".into())
    };
    if code.trim().len() != CODE_BYTES * 2 {
        return Err(not_valid());
    }
    let row: Option<RedeemRow> = conn
        .query_row(
            "SELECT id, role, node_id, mode, grant_valid_to_ns, status, expires_at_ns,
                    created_by, approved_by, redeemed_by, grant_id, grant_valid_from_ns, person_id
             FROM staff_invite WHERE code_sha256 = ?1",
            [hash(code).as_slice()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        role,
        node_id,
        mode,
        valid_to,
        status,
        exp,
        created_by,
        approved_by,
        redeemed_by,
        grant_id,
        valid_from,
        hire_person,
    )) = row
    else {
        return Err(not_valid());
    };
    let role = Role::from_key(&role).ok_or_else(|| CoreError::Db("bad role".into()))?;
    let mode = Mode::from_key(&mode).ok_or_else(|| CoreError::Db("bad mode".into()))?;
    let (place, organization) = names(conn, node_id)?;
    match Status::from_row(&status, exp as u64, ctx.now_ns) {
        Status::Redeemed if redeemed_by.as_deref() == Some(ctx.actor.as_str()) => {
            // Opening the link again after joining: nothing new, just say so.
            let grant_id = grant_id.unwrap_or_default();
            return Ok(Joined {
                role,
                node_id,
                place,
                organization,
                grant_id,
                starts_at_ns: ctx.now_ns,
            });
        }
        Status::Redeemed => {
            return Err(CoreError::Invalid(
                "this invite has already been used; ask the person who invited you for a new one"
                    .into(),
            ))
        }
        Status::Revoked => {
            return Err(CoreError::Invalid(
                "this invite was cancelled; ask the person who invited you for a new one".into(),
            ))
        }
        Status::Expired => {
            return Err(CoreError::Invalid(
                "this invite has expired; ask the person who invited you for a new one".into(),
            ))
        }
        Status::AwaitingApproval => {
            return Err(CoreError::Invalid(
                "this invite is still waiting for approval".into(),
            ))
        }
        Status::Open => {}
    }
    // The grant is given by the inviter (or approver), who must still hold the
    // right to give it; the redeemer gains nothing they weren't offered.
    let giver = approved_by.unwrap_or(created_by);
    let giver_ctx = Ctx {
        actor: giver,
        now_ns: ctx.now_ns,
    };
    let existing = access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .into_iter()
        .find(|g| {
            g.role == role
                && g.node_id == node_id
                && g.mode == mode
                && g.valid_to_ns == valid_to.map(|t| t as u64)
        });
    let (grant_id, starts_at_ns) = match existing {
        Some(g) => (g.id, g.valid_from_ns),
        None => {
            let input = GrantInput {
                custom_role_id: None,
                principal: ctx.actor.clone(),
                role,
                node_id,
                mode,
                // A hire's access starts on the start date (#77).
                valid_from_ns: valid_from
                    .map(|t: i64| t as u64)
                    .filter(|t| *t > ctx.now_ns),
                valid_to_ns: valid_to.map(|t| t as u64),
            };
            let gid = access::grant(conn, &giver_ctx, &input).map_err(|e| match e {
                CoreError::Denied(m) if m.contains("your own access") => {
                    CoreError::Invalid("you can't accept an invite you sent yourself".into())
                }
                CoreError::Denied(_) => CoreError::Invalid(
                    "this invite can no longer be used: the person who sent it no longer has that \
                     access; ask the owner for a new one"
                        .into(),
                ),
                other => other,
            })?;
            let from: i64 = conn.query_row(
                "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
                [gid],
                |r| r.get(0),
            )?;
            (gid, from as u64)
        }
    };
    // A hire's invite links the person who accepts to their directory record,
    // unless that sign-in already belongs to someone else.
    if let Some(person) = hire_person {
        let taken: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM person WHERE principal = ?1 AND id <> ?2)",
            (&ctx.actor, person),
            |r| r.get(0),
        )?;
        if !taken {
            conn.execute(
                "UPDATE person SET principal = ?2 WHERE id = ?1 AND (principal IS NULL OR principal = '')",
                (person, &ctx.actor),
            )?;
        }
    }
    conn.execute(
        "UPDATE staff_invite SET status = 'redeemed', redeemed_by = ?2, redeemed_at_ns = ?3, grant_id = ?4
         WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64, grant_id),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.redeem")
            .node(node_id)
            .record(&format!("staff_invite:{id}"))
            .after(format!("grant:{grant_id}").as_bytes()),
    )?;
    Ok(Joined {
        role,
        node_id,
        place,
        organization,
        grant_id,
        starts_at_ns,
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::fixture::{ctx, sample, Sample, ADMIN, MANAGER, NOW, OWNER, STAFF};

    #[test]
    fn sign_in_hint_names_only_certain_providers() {
        assert_eq!(sign_in_hint("Alex.Nguyen@Gmail.com"), Some("google"));
        assert_eq!(sign_in_hint("a@icloud.com"), Some("apple"));
        assert_eq!(sign_in_hint("a@hotmail.com"), Some("microsoft"));
        assert_eq!(sign_in_hint("a@lonestar.example"), None);
        assert_eq!(sign_in_hint("not an email"), None);
        assert_eq!(sign_in_hint("a@gmail.com.evil.example"), None);
    }

    const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
    const NEWBIE: &str = "newbie-principal";

    fn input(s: &Sample, role: Role, node: i64) -> InviteInput {
        let _ = s;
        InviteInput {
            email: Some("new.person@example.com".into()),
            role,
            node_id: node,
            mode: Mode::Operate,
            grant_valid_to_ns: None,
            needs_approval: false,
            app_origin: ORIGIN.into(),
            language: Default::default(),
        }
    }

    fn at(actor: &str, now: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now,
        }
    }

    fn has_role(s: &Sample, who: &str, role: Role, node: i64, now: u64) -> bool {
        access::active_grants(&s.conn, who, now)
            .unwrap()
            .iter()
            .any(|g| g.role == role && g.node_id == node)
    }

    #[test]
    fn an_invite_marked_vietnamese_is_emailed_in_vietnamese() {
        let s = sample();
        let mut i = input(&s, Role::Staff, s.location_1);
        i.language = crate::mail_text::Lang::Vi;
        create(&s.conn, &ctx(MANAGER), &i, [9; CODE_BYTES]).unwrap();
        let (subject, body): (String, String) = s
            .conn
            .query_row(
                "SELECT subject, body_text FROM email_outbox WHERE kind = 'invitation' ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(subject.starts_with("Bạn được mời tham gia"), "{subject}");
        assert!(body.contains("với vai trò Nhân viên tại"), "{body}");
        assert!(body.contains(&format!("{ORIGIN}/join#")));
        // English stays as it was.
        create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [8; CODE_BYTES],
        )
        .unwrap();
        let subject: String = s
            .conn
            .query_row(
                "SELECT subject FROM email_outbox WHERE kind = 'invitation' ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(subject.starts_with("You're invited to join"));
    }

    /// Acceptance criterion: when redeemed, the grant starts and the code can
    /// never be used again.
    #[test]
    fn a_redeemed_invite_grants_access_once() {
        let s = sample();
        let issued = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [7; CODE_BYTES],
        )
        .unwrap();
        let code = issued.code.clone().unwrap();
        assert_eq!(issued.link.unwrap(), format!("{ORIGIN}/join#{code}"));
        assert!(issued.emailed);
        assert!(is_open(&s.conn, NOW).unwrap());
        let joined = redeem(&s.conn, &at(NEWBIE, NOW + 5), &code).unwrap();
        assert_eq!((joined.role, joined.node_id), (Role::Staff, s.location_1));
        assert!(has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 5));
        // Someone else can never use it again.
        let again = redeem(&s.conn, &at("someone-else", NOW + 6), &code);
        assert!(matches!(again, Err(CoreError::Invalid(m)) if m.contains("already been used")));
        // The same person opening the link again gets no second grant.
        let twice = redeem(&s.conn, &at(NEWBIE, NOW + 7), &code).unwrap();
        assert_eq!(twice.grant_id, joined.grant_id);
        let n = access::active_grants(&s.conn, NEWBIE, NOW + 8)
            .unwrap()
            .len();
        assert_eq!(n, 1);
        let list = list(&s.conn, &ctx(MANAGER), s.location_1).unwrap();
        assert_eq!(list[0].status, Status::Redeemed);
        assert_eq!(list[0].redeemed_by.as_deref(), Some(NEWBIE));
        assert_eq!(list[0].email_state, Some(EmailState::Queued));
    }

    /// Decision 0042: nobody is invited straight in as Owner, and an Owner
    /// invite made before the rule can't be redeemed.
    #[test]
    fn nobody_is_invited_as_owner() {
        let s = sample();
        let e = create(
            &s.conn,
            &ctx(OWNER),
            &input(&s, Role::Owner, s.root),
            [5; CODE_BYTES],
        )
        .unwrap_err();
        assert!(
            matches!(&e, CoreError::Invalid(m) if m.contains("handing over")),
            "{e:?}"
        );
        let issued = create(
            &s.conn,
            &ctx(OWNER),
            &input(&s, Role::Admin, s.root),
            [6; CODE_BYTES],
        )
        .unwrap();
        s.conn
            .execute("UPDATE staff_invite SET role = 'owner'", [])
            .unwrap();
        let code = issued.code.unwrap();
        assert!(redeem(&s.conn, &at(NEWBIE, NOW + 5), &code).is_err());
        assert!(!has_role(&s, NEWBIE, Role::Owner, s.root, NOW + 5));
    }

    /// Acceptance criterion: a manager at Location A can't invite an Admin.
    #[test]
    fn invites_stay_within_what_you_can_grant() {
        let s = sample();
        let mut i = input(&s, Role::Admin, s.root);
        assert!(matches!(
            create(&s.conn, &ctx(MANAGER), &i, [1; CODE_BYTES]),
            Err(CoreError::Denied(_))
        ));
        i.node_id = s.location_1;
        assert!(create(&s.conn, &ctx(MANAGER), &i, [1; CODE_BYTES]).is_err());
        // Staff at another location: denied too.
        let other = input(&s, Role::Staff, s.location_2);
        assert!(matches!(
            create(&s.conn, &ctx(MANAGER), &other, [1; CODE_BYTES]),
            Err(CoreError::Denied(_))
        ));
        // Staff can't invite anyone.
        let st = input(&s, Role::Staff, s.location_1);
        assert!(matches!(
            create(&s.conn, &ctx(STAFF), &st, [1; CODE_BYTES]),
            Err(CoreError::Denied(_))
        ));
        // An admin can't invite an Admin either; the owner can.
        let adm = input(&s, Role::Admin, s.root);
        assert!(matches!(
            create(&s.conn, &ctx(ADMIN), &adm, [1; CODE_BYTES]),
            Err(CoreError::Denied(_))
        ));
        assert!(create(&s.conn, &ctx(OWNER), &adm, [1; CODE_BYTES]).is_ok());
    }

    /// Acceptance criterion: an expired invite shows a clear message and grants nothing.
    #[test]
    fn an_expired_invite_grants_nothing() {
        let s = sample();
        let code = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [3; CODE_BYTES],
        )
        .unwrap()
        .code
        .unwrap();
        let late = NOW + INVITE_TTL_NS;
        let r = redeem(&s.conn, &at(NEWBIE, late), &code);
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("expired")));
        assert!(!has_role(&s, NEWBIE, Role::Staff, s.location_1, late));
        assert!(!is_open(&s.conn, late).unwrap());
    }

    /// Acceptance criterion: an Admin or Owner invite emails the owner when
    /// created (and the grant waits like any Admin grant).
    #[test]
    fn admin_invites_email_the_owner() {
        let s = sample();
        email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let mut i = input(&s, Role::Admin, s.root);
        i.email = None;
        let before = email::counts(&s.conn).unwrap().0;
        let issued = create(&s.conn, &ctx(OWNER), &i, [5; CODE_BYTES]).unwrap();
        assert_eq!(
            email::counts(&s.conn).unwrap().0,
            before + 1,
            "owner alert queued"
        );
        let subject: String = s
            .conn
            .query_row(
                "SELECT subject FROM email_outbox ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(subject, "Admin invite created");
        assert!(!issued.emailed, "no invitee address: QR only");
        redeem(&s.conn, &at(NEWBIE, NOW + 1), &issued.code.unwrap()).unwrap();
    }

    #[test]
    fn invites_that_need_approval_wait_for_someone_else() {
        let s = sample();
        let mut i = input(&s, Role::Accountant, s.company_a);
        i.needs_approval = true;
        let issued = create(&s.conn, &ctx(ADMIN), &i, [1; CODE_BYTES]).unwrap();
        assert_eq!(
            (issued.status, issued.code.clone()),
            (Status::AwaitingApproval, None)
        );
        assert!(!is_open(&s.conn, NOW).unwrap());
        assert!(matches!(
            approve(&s.conn, &ctx(ADMIN), issued.id, [2; CODE_BYTES], ORIGIN),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            approve(&s.conn, &ctx(MANAGER), issued.id, [2; CODE_BYTES], ORIGIN),
            Err(CoreError::Denied(_))
        ));
        let ok = approve(&s.conn, &ctx(OWNER), issued.id, [2; CODE_BYTES], ORIGIN).unwrap();
        assert!(ok.emailed);
        redeem(&s.conn, &at(NEWBIE, NOW + 1), &ok.code.unwrap()).unwrap();
        assert!(has_role(&s, NEWBIE, Role::Accountant, s.company_a, NOW + 1));
    }

    #[test]
    fn revoked_and_replaced_invites_stop_working() {
        let s = sample();
        let first = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [1; CODE_BYTES],
        )
        .unwrap();
        // Inviting the same address to the same place again replaces the first.
        let second = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [2; CODE_BYTES],
        )
        .unwrap();
        let r = redeem(
            &s.conn,
            &at(NEWBIE, NOW + 1),
            first.code.as_deref().unwrap(),
        );
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("cancelled")));
        revoke(&s.conn, &ctx(MANAGER), second.id).unwrap();
        assert!(redeem(
            &s.conn,
            &at(NEWBIE, NOW + 2),
            second.code.as_deref().unwrap()
        )
        .is_err());
        assert!(revoke(&s.conn, &ctx(MANAGER), second.id).is_err());
        assert!(matches!(
            revoke(&s.conn, &ctx(STAFF), first.id),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn an_inviter_who_lost_access_can_no_longer_bring_people_in() {
        let s = sample();
        let issued = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [1; CODE_BYTES],
        )
        .unwrap();
        let mgr_grant = access::list_grants(&s.conn, &ctx(OWNER), s.location_1)
            .unwrap()
            .into_iter()
            .find(|g| g.principal == MANAGER)
            .unwrap();
        access::revoke(&s.conn, &ctx(OWNER), mgr_grant.id).unwrap();
        let r = redeem(
            &s.conn,
            &at(NEWBIE, NOW + 1),
            issued.code.as_deref().unwrap(),
        );
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("no longer")));
        assert!(!has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 1));
        // The inviter can't accept their own invite either.
        let own = create(
            &s.conn,
            &ctx(OWNER),
            &input(&s, Role::Staff, s.location_1),
            [9; CODE_BYTES],
        )
        .unwrap();
        let r = redeem(&s.conn, &at(OWNER, NOW + 1), own.code.as_deref().unwrap());
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("yourself")));
    }

    #[test]
    fn wrong_codes_are_rate_limited() {
        let s = sample();
        let code = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [1; CODE_BYTES],
        )
        .unwrap()
        .code
        .unwrap();
        for _ in 0..MAX_FAILURES_PER_HOUR {
            assert!(redeem(&s.conn, &at(NEWBIE, NOW), &"0".repeat(64)).is_err());
            record_failure(&s.conn, NEWBIE, NOW).unwrap();
        }
        let r = redeem(&s.conn, &at(NEWBIE, NOW + 1), &code);
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("too many")));
        // An hour later it works.
        assert!(redeem(&s.conn, &at(NEWBIE, NOW + HOUR_NS + 1), &code).is_ok());
        assert!(matches!(
            redeem(&s.conn, &at(ANONYMOUS, NOW), &code),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn only_the_hash_is_stored_and_origins_are_checked() {
        let s = sample();
        let code = create(
            &s.conn,
            &ctx(MANAGER),
            &input(&s, Role::Staff, s.location_1),
            [4; CODE_BYTES],
        )
        .unwrap()
        .code
        .unwrap();
        let stored: Vec<u8> = s
            .conn
            .query_row("SELECT code_sha256 FROM staff_invite", [], |r| r.get(0))
            .unwrap();
        assert_ne!(hex(&stored), code);
        for ok in [ORIGIN, "https://abc.ic0.app/", "http://localhost:5173"] {
            assert!(valid_origin(ok).is_ok(), "{ok}");
        }
        for bad in [
            "https://evil.com",
            "http://x.icp0.io",
            "https://.icp0.io",
            "https://a.icp0.io.evil.com",
            "javascript:alert(1)",
            "http://localhost:",
        ] {
            assert!(valid_origin(bad).is_err(), "{bad}");
        }
        let mut i = input(&s, Role::Staff, s.location_1);
        i.app_origin = "https://evil.com".into();
        assert!(create(&s.conn, &ctx(MANAGER), &i, [4; CODE_BYTES]).is_err());
        i.app_origin = ORIGIN.into();
        i.email = Some("not an email".into());
        assert!(create(&s.conn, &ctx(MANAGER), &i, [4; CODE_BYTES]).is_err());
    }
    #[test]
    fn a_canister_accepts_only_its_own_app_address() {
        set_app_origins(vec![
            "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io".into(),
            "https://7exqs-eyaaa-aaaay-aafrq-cai.ic0.app".into(),
        ]);
        assert!(valid_origin("https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io/").is_ok());
        assert!(valid_origin("https://7exqs-eyaaa-aaaay-aafrq-cai.ic0.app").is_ok());
        for bad in [
            "https://evil-aaaaa-aaaaa-aaaaa-cai.icp0.io",
            "http://localhost:5173",
        ] {
            assert!(valid_origin(bad).is_err(), "{bad}");
        }
        // No frontend known (a local replica): local development only.
        set_app_origins(vec![]);
        assert!(valid_origin("http://localhost:5173").is_ok());
        assert!(valid_origin("https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io").is_err());
        APP_ORIGINS.with(|a| *a.borrow_mut() = None);
    }
}
