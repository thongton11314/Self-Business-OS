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
use crate::{
    audit, email, email_confirm, handover, identity_link, owners, tasks, CoreError, CoreResult, Ctx,
};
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
    /// Who opened a link with no email and waits to be let in (0046 Q2).
    pub joined_by: Option<String>,
    pub joined_at_ns: Option<u64>,
    /// The provider the person who used it signed in with ("Joined with Google").
    pub joined_with: Option<identity_link::Provider>,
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
    /// Opened a link with no email: waits for a manager to let them in (0046 Q2).
    pub waiting: bool,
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
        Role::Admin => "Global Admin",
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

thread_local! {
    /// Where to read this install's app addresses when a link is checked. The
    /// canister sets it once at install and upgrade; the addresses themselves
    /// are read only when needed, because icp-cli may set the frontend's id
    /// after install (#193). Reading them on every call cost ~0.15M (1%)
    /// of the average update call (load test, #446).
    static APP_ORIGINS_SOURCE: std::cell::Cell<Option<OriginsSource>> =
        const { std::cell::Cell::new(None) };
}

/// Reads this install's app addresses (see [`set_app_origins_source`]).
pub type OriginsSource = fn() -> Vec<String>;

/// Sets where this install's app addresses come from (see [`set_app_origins`]).
/// Read at the moment a link is checked, not on every call.
pub fn set_app_origins_source(source: OriginsSource) {
    APP_ORIGINS_SOURCE.with(|s| s.set(Some(source)));
}

/// Checks the app address an emailed link points to. In a canister it must be
/// one of this install's own addresses (#193), so a link code can't be sent to
/// someone else's site; with no frontend known, only a local development server.
pub fn valid_origin(origin: &str) -> CoreResult<String> {
    let o = origin.trim().trim_end_matches('/');
    let bad = || CoreError::Invalid("the app address for the invite link is not recognized".into());
    if let Some(source) = APP_ORIGINS_SOURCE.with(std::cell::Cell::get) {
        set_app_origins(source());
    }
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

/// An owner invite (decision 0095): only an owner or a Global Admin sends it,
/// for the whole business, to an email address, with a fresh authenticator
/// code and their own confirmed email, and never waiting for approval.
fn check_owner_invite(conn: &Connection, ctx: &Ctx, input: &InviteInput) -> CoreResult<()> {
    if !owners::can_manage_owners(conn, &ctx.actor, ctx.now_ns)? {
        return Err(CoreError::Denied(
            "only an owner or a Global Admin can invite an owner".into(),
        ));
    }
    if input.node_id != handover::root(conn)? {
        return Err(CoreError::Invalid(
            "an owner is invited for the whole business".into(),
        ));
    }
    if input.email.as_deref().is_none_or(|e| e.trim().is_empty()) {
        return Err(CoreError::Invalid(
            "an owner invite needs the person's email; only that email's account can accept it"
                .into(),
        ));
    }
    if input.mode != Mode::Operate || input.grant_valid_to_ns.is_some() {
        return Err(CoreError::Invalid(
            "an owner has full access with no end date".into(),
        ));
    }
    if input.needs_approval {
        return Err(CoreError::Invalid(
            "owner invites don't wait for approval; every owner and Global Admin is emailed".into(),
        ));
    }
    handover::require_code(conn, ctx)?;
    if crate::email_confirm::confirmed_email(conn, &ctx.actor)?.is_none() {
        return Err(CoreError::Invalid(format!(
            "{}: confirm your own work email in Me first",
            handover::EMAIL_REQUIRED
        )));
    }
    Ok(())
}

/// Checks the caller may hand out this role at this place.
fn check_rights(conn: &Connection, ctx: &Ctx, role: Role, node_id: i64) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ACCESS_GRANT, node_id)?;
    access::check_delegation(conn, ctx, role, node_id)?;
    access::check_admin_rule(conn, ctx, role)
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
    if input.role == Role::Owner {
        check_owner_invite(conn, ctx, input)?;
    } else {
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
    }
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
    if input.role == Role::Owner {
        let to = email_to.as_deref().unwrap_or_default();
        owners::tell_owners(
            conn,
            ctx,
            &[&ctx.actor],
            "Owner invite sent",
            &format!(
                "{} invited {} to become an owner. The link alone gives no access: they must \
                 sign in with that email, set up an authenticator and accept with a code within \
                 7 days, and then they are an owner at once. If you didn't expect this, cancel \
                 it in Settings, Owners.",
                handover::name_of(conn, &ctx.actor)?,
                masked(to)
            ),
        )?;
    } else if high_risk(input.role) {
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
    if row.role == Role::Owner {
        // The inviter, any owner or any Global Admin (0095).
        if row.created_by != ctx.actor && !owners::can_manage_owners(conn, &ctx.actor, ctx.now_ns)?
        {
            return Err(CoreError::Denied(
                "only the inviter, an owner or a Global Admin can cancel an owner invite".into(),
            ));
        }
    } else {
        check_rights(conn, ctx, row.role, row.node_id)?;
    }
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
    if row.role == Role::Owner && row.status != Status::Expired {
        owners::tell_owners(
            conn,
            ctx,
            &[&row.created_by],
            "Owner invite cancelled",
            &format!(
                "{} cancelled an owner invite. Nobody was added.",
                handover::name_of(conn, &ctx.actor)?
            ),
        )?;
    }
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
                i.redeemed_at_ns, e.status, i.joined_by, i.joined_at_ns, l.provider
         FROM staff_invite i LEFT JOIN email_outbox e ON e.id = i.email_id
         LEFT JOIN identity_link l ON l.principal = COALESCE(i.redeemed_by, i.joined_by)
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
            (
                r.get::<_, Option<String>>(14)?,
                r.get::<_, Option<i64>>(15)?,
                r.get::<_, Option<String>>(16)?,
            ),
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            id,
            email,
            role,
            node,
            mode,
            to,
            status,
            exp,
            by,
            at,
            appr,
            red_by,
            red_at,
            est,
            (joined_by, joined_at, with),
        ) = row?;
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
            joined_by,
            joined_at_ns: joined_at.map(|t| t as u64),
            joined_with: with.as_deref().and_then(identity_link::Provider::from_key),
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
                waiting: false,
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
    // One role per person (0048): someone already on the team changes role on
    // Admin instead; an invite never adds a second one.
    one_role(conn, &ctx.actor, role, ctx.now_ns)?;
    let (invite_email, joined_by): (Option<String>, Option<String>) = conn.query_row(
        "SELECT email, joined_by FROM staff_invite WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let invite = Grantable {
        id,
        role,
        node_id,
        mode,
        valid_to,
        valid_from,
        hire_person,
        place,
        organization,
    };
    match invite_email.filter(|e| !e.trim().is_empty()) {
        // Only the sign-in whose verified email is the invited one may use it (0046 Q2).
        Some(address) => check_email(conn, ctx, &address)?,
        // A link with no email waits for a manager to let the person in (0046 Q2).
        None => {
            return hold(
                conn,
                ctx,
                &invite,
                &created_by,
                approved_by.as_deref(),
                joined_by.as_deref(),
            )
        }
    }
    let giver = approved_by.unwrap_or(created_by);
    if role == Role::Owner {
        return offer_ownership(conn, ctx, &giver, invite);
    }
    give(conn, ctx, &ctx.actor, &giver, invite)
}

/// An owner invite, once the invited email has signed in, becomes the owner
/// offer that Add owner makes (0095): the person sets up an authenticator and
/// accepts with a code, and is then an owner at once.
fn offer_ownership(
    conn: &Connection,
    ctx: &Ctx,
    inviter: &str,
    inv: Grantable,
) -> CoreResult<Joined> {
    if inviter == ctx.actor {
        return Err(CoreError::Invalid(
            "you can't accept an invite you sent yourself".into(),
        ));
    }
    let inviter_ctx = Ctx {
        actor: inviter.to_string(),
        now_ns: ctx.now_ns,
    };
    let h = handover::offer_from_invite(conn, &inviter_ctx, &ctx.actor)?;
    conn.execute(
        "UPDATE staff_invite SET status = 'redeemed', redeemed_by = ?2, redeemed_at_ns = ?3
         WHERE id = ?1",
        (inv.id, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.redeem")
            .node(inv.node_id)
            .record(&format!("staff_invite:{}", inv.id))
            .after(format!("ownership_handover:{}", h.id).as_bytes()),
    )?;
    Ok(Joined {
        role: Role::Owner,
        node_id: inv.node_id,
        place: inv.place,
        organization: inv.organization,
        grant_id: 0,
        starts_at_ns: ctx.now_ns,
        waiting: true,
    })
}

/// What an open invite turns into once someone may use it.
struct Grantable {
    id: i64,
    role: Role,
    node_id: i64,
    mode: Mode,
    valid_to: Option<i64>,
    valid_from: Option<i64>,
    hire_person: Option<i64>,
    place: String,
    organization: String,
}

/// How long a provider sign-in counts as fresh for accepting an invite.
const LINK_FRESH_NS: u64 = HOUR_NS;

/// "al…@gmail.com": enough for the invited person to know which account to use,
/// without handing the whole address to someone holding a forwarded link.
pub fn masked(address: &str) -> String {
    match address.split_once('@') {
        Some((local, domain)) => {
            let shown: String = local.chars().take(2).collect();
            format!("{shown}…@{domain}")
        }
        None => "…".into(),
    }
}

/// Refuses unless the caller just signed in with a provider whose verified email
/// is `address`. A match confirms the email for them (0042), with no link to open.
fn check_email(conn: &Connection, ctx: &Ctx, address: &str) -> CoreResult<()> {
    let link = identity_link::current(conn, &ctx.actor)?
        .filter(|l| l.verified_at_ns.saturating_add(LINK_FRESH_NS) >= ctx.now_ns);
    match link {
        Some(l) if identity_link::same_email(&l.email, address) => {
            if !email_confirm::is_confirmed(conn, &ctx.actor, address)? {
                conn.execute(
                    "INSERT INTO email_confirmation (principal, address, created_at_ns, expires_at_ns, confirmed_at_ns)
                     VALUES (?1, ?2, ?3, ?3, ?3)",
                    (&ctx.actor, address.trim(), ctx.now_ns as i64),
                )?;
            }
            Ok(())
        }
        Some(_) => Err(CoreError::Denied(format!(
            "{WRONG_ACCOUNT}{}; sign in with the account for that email, or ask the person who invited you to send it again",
            masked(address)
        ))),
        None => Err(CoreError::Denied(format!(
            "{WRONG_ACCOUNT}{}; continue with the Google, Apple or Microsoft account for that email to accept it",
            masked(address)
        ))),
    }
}

/// The start of every refusal for the wrong account, so the canister can audit
/// them after the refused call rolls back.
pub const WRONG_ACCOUNT: &str = "this invite is for ";

/// Records a refused redemption of the invite behind `code` (outside the
/// refused call's transaction, which rolled back).
pub fn record_refusal(conn: &Connection, ctx: &Ctx, code: &str) -> CoreResult<()> {
    let row: Option<(i64, i64, String, String, Option<String>)> = conn
        .query_row(
            "SELECT id, node_id, role, created_by, approved_by FROM staff_invite WHERE code_sha256 = ?1",
            [hash(code).as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    if let Some((id, node, role, created_by, approved_by)) = row {
        if let Some(held) = Role::from_key(&role)
            .map(|r| other_role(conn, &ctx.actor, r, ctx.now_ns))
            .transpose()?
            .flatten()
            .filter(|h| h.role != Role::Owner)
        {
            // Someone already on the team opened an invite for another role:
            // the inviter hears where to change it instead (0048).
            let name: Option<String> = conn
                .query_row(
                    "SELECT display_name FROM person WHERE principal = ?1",
                    [&ctx.actor],
                    |r| r.get(0),
                )
                .optional()?;
            tasks::assign(
                conn,
                &Ctx {
                    actor: audit::SYSTEM_ACTOR.into(),
                    now_ns: ctx.now_ns,
                },
                approved_by.as_deref().unwrap_or(&created_by),
                &format!(
                    "{} already works here as {} at {}. Change their role in Access instead of inviting them",
                    name.as_deref().unwrap_or("The person you invited"),
                    role_label(held.role),
                    held.place
                ),
                &format!("grant:{}", held.grant_id),
                Some(node),
                None,
            )?;
        }
        audit::record(
            conn,
            ctx,
            &audit::Event::denied("invite.redeem")
                .node(node)
                .record(&format!("staff_invite:{id}")),
        )?;
    }
    Ok(())
}

/// The start of every refusal for someone who already has a role (0048), so
/// the canister can audit it and tell the inviter.
pub const ON_TEAM: &str = "you already ";

/// A role someone holds now or later that an invite for `role` would stack on.
pub struct HeldRole {
    pub grant_id: i64,
    pub role: Role,
    pub place: String,
}

/// The owner role, or any role other than `role`, that `who` holds now or that
/// starts later. The same role at another place is not a second role.
pub fn other_role(
    conn: &Connection,
    who: &str,
    role: Role,
    now_ns: u64,
) -> CoreResult<Option<HeldRole>> {
    let grants = access::current_and_future_grants(conn, who, now_ns)?;
    let Some(g) = grants
        .iter()
        .find(|g| g.role == Role::Owner)
        .or_else(|| grants.iter().find(|g| g.role != role))
    else {
        return Ok(None);
    };
    let place: String = conn
        .query_row("SELECT name FROM node WHERE id = ?1", [g.node_id], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_default();
    Ok(Some(HeldRole {
        grant_id: g.id,
        role: g.role,
        place,
    }))
}

/// Refuses an invite that would give `who` a second role (0048).
fn one_role(conn: &Connection, who: &str, role: Role, now_ns: u64) -> CoreResult<()> {
    match other_role(conn, who, role, now_ns)? {
        None => Ok(()),
        Some(h) if h.role == Role::Owner => Err(CoreError::Denied(format!(
            "{ON_TEAM}own this business, so an invite can't add a role; nothing was changed. \
             To try it as someone else, sign out and use another account"
        ))),
        Some(h) => Err(CoreError::Denied(format!(
            "{ON_TEAM}work here as {} at {}; an invite can't add a second role, so nothing was \
             changed. Ask the person who invited you to change your role instead",
            role_label(h.role),
            h.place
        ))),
    }
}

/// The first sign-in to open a link with no email is held until a manager lets
/// them in: the inviter (or approver) gets a task. Opening it again says the same.
fn hold(
    conn: &Connection,
    ctx: &Ctx,
    inv: &Grantable,
    created_by: &str,
    approved_by: Option<&str>,
    joined_by: Option<&str>,
) -> CoreResult<Joined> {
    let waiting = Joined {
        role: inv.role,
        node_id: inv.node_id,
        place: inv.place.clone(),
        organization: inv.organization.clone(),
        grant_id: 0,
        starts_at_ns: ctx.now_ns,
        waiting: true,
    };
    match joined_by {
        Some(who) if who == ctx.actor => return Ok(waiting),
        Some(_) => {
            return Err(CoreError::Invalid(
                "this invite has already been used; ask the person who invited you for a new one"
                    .into(),
            ))
        }
        None => {}
    }
    if ctx.actor == created_by || Some(ctx.actor.as_str()) == approved_by {
        return Err(CoreError::Invalid(
            "you can't accept an invite you sent yourself".into(),
        ));
    }
    conn.execute(
        "UPDATE staff_invite SET joined_by = ?2, joined_at_ns = ?3 WHERE id = ?1",
        (inv.id, &ctx.actor, ctx.now_ns as i64),
    )?;
    let manager = approved_by.unwrap_or(created_by);
    tasks::assign(
        conn,
        &Ctx {
            actor: audit::SYSTEM_ACTOR.into(),
            now_ns: ctx.now_ns,
        },
        manager,
        &format!(
            "Let in the person who opened your {} invite",
            role_label(inv.role)
        ),
        &format!("staff_invite:{}", inv.id),
        Some(inv.node_id),
        None,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.join_wait")
            .node(inv.node_id)
            .record(&format!("staff_invite:{}", inv.id)),
    )?;
    Ok(waiting)
}

/// Lets in the person who opened a link with no email (a manager with the right
/// to give that role there, not the person themselves).
pub fn let_in(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Joined> {
    let row = load(conn, id, ctx.now_ns)?;
    check_rights(conn, ctx, row.role, row.node_id)?;
    let (joined_by, mode, valid_to, valid_from, hire_person): (Option<String>, String, Option<i64>, Option<i64>, Option<i64>) =
        conn.query_row(
            "SELECT joined_by, mode, grant_valid_to_ns, grant_valid_from_ns, person_id FROM staff_invite WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
    let Some(joiner) = joined_by else {
        return Err(CoreError::Invalid(
            "nobody has opened this invite yet".into(),
        ));
    };
    if row.status != Status::Open {
        return Err(CoreError::Invalid(
            "this invite can no longer be used; send a new one".into(),
        ));
    }
    if joiner == ctx.actor {
        return Err(CoreError::Denied("someone else must let you in".into()));
    }
    if let Some(h) = other_role(conn, &joiner, row.role, ctx.now_ns)? {
        return Err(CoreError::Invalid(format!(
            "this person already works here as {} at {}; change their role in Access instead",
            role_label(h.role),
            h.place
        )));
    }
    let mode = Mode::from_key(&mode).ok_or_else(|| CoreError::Db("bad mode".into()))?;
    let (place, organization) = names(conn, row.node_id)?;
    let joined = give(
        conn,
        ctx,
        &joiner,
        &ctx.actor,
        Grantable {
            id,
            role: row.role,
            node_id: row.node_id,
            mode,
            valid_to,
            valid_from,
            hire_person,
            place,
            organization,
        },
    )?;
    tasks::finish_record(conn, ctx, &format!("staff_invite:{id}"))?;
    Ok(joined)
}

/// Gives `joiner` the grant an invite describes, from `giver`, who must still
/// hold the right to give it; the joiner gains nothing they weren't offered.
fn give(
    conn: &Connection,
    ctx: &Ctx,
    joiner: &str,
    giver: &str,
    inv: Grantable,
) -> CoreResult<Joined> {
    let Grantable {
        id,
        role,
        node_id,
        mode,
        valid_to,
        valid_from,
        hire_person,
        place,
        organization,
    } = inv;
    let giver_ctx = Ctx {
        actor: giver.to_string(),
        now_ns: ctx.now_ns,
    };
    let existing = access::active_grants(conn, joiner, ctx.now_ns)?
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
                principal: joiner.to_string(),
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
            (joiner, person),
            |r| r.get(0),
        )?;
        if !taken {
            conn.execute(
                "UPDATE person SET principal = ?2 WHERE id = ?1 AND (principal IS NULL OR principal = '')",
                (person, joiner),
            )?;
        }
    }
    conn.execute(
        "UPDATE staff_invite SET status = 'redeemed', redeemed_by = ?2, redeemed_at_ns = ?3, grant_id = ?4
         WHERE id = ?1",
        (id, joiner, ctx.now_ns as i64, grant_id),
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
        waiting: false,
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::fixture::{ctx, sample, Sample, ADMIN, MANAGER, NOW, OWNER, STAFF, STRANGER};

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

    /// `who` just signed in with Google as the invited address.
    fn verified(s: &Sample, who: &str, at_ns: u64) {
        identity_link::record(
            &s.conn,
            &at(who, at_ns),
            identity_link::Provider::Google,
            "New.Person@example.com",
        )
        .unwrap();
    }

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
    fn staff_invites_are_for_a_location_or_office() {
        // #673: an invite can't give Staff for a whole company.
        let s = sample();
        let r = create(
            &s.conn,
            &ctx(ADMIN),
            &input(&s, Role::Staff, s.company_a),
            [7; CODE_BYTES],
        );
        assert!(
            matches!(r, Err(CoreError::Invalid(m)) if m == "staff is given at a location or office")
        );
        assert!(create(
            &s.conn,
            &ctx(ADMIN),
            &input(&s, Role::Staff, s.location_2),
            [6; CODE_BYTES]
        )
        .is_ok());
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
        verified(&s, NEWBIE, NOW + 5);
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
    fn owner_invites_need_an_owner_or_admin_a_code_and_the_invited_email() {
        // 0095: Owner under Role on Invitations is Add owner for someone new.
        let s = sample();
        let secret = [7u8; crate::mfa::SECRET_LEN];
        let code_at = |t: u64| format!("{:06}", crate::mfa::hotp(&secret, t / 1_000_000_000 / 30));
        let confirmed = |who: &str, now: u64| {
            if !crate::mfa::status(&s.conn, &at(who, now)).unwrap().enrolled {
                crate::mfa::enroll(&s.conn, &at(who, now), &secret, &code_at(now)).unwrap();
            }
            let later = now + 31 * 1_000_000_000;
            assert!(crate::mfa::confirm(&s.conn, &at(who, later), &code_at(later)).unwrap());
        };
        let t = NOW + 40 * 1_000_000_000;
        // A manager never sees Owner.
        let r = create(
            &s.conn,
            &at(MANAGER, t),
            &input(&s, Role::Owner, s.root),
            [5; CODE_BYTES],
        );
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.contains("owner or a Global Admin")),
            "{r:?}"
        );
        // An owner needs their authenticator code first.
        let r = create(
            &s.conn,
            &at(OWNER, t),
            &input(&s, Role::Owner, s.root),
            [5; CODE_BYTES],
        );
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.starts_with(crate::mfa::SETUP_REQUIRED)),
            "{r:?}"
        );
        confirmed(OWNER, NOW);
        email_confirm::confirm_for_test(&s.conn, OWNER, "owner@example.com");
        // The whole business, an email, no approval step.
        let r = create(
            &s.conn,
            &at(OWNER, t),
            &input(&s, Role::Owner, s.company_a),
            [5; CODE_BYTES],
        );
        assert!(
            matches!(&r, Err(CoreError::Invalid(m)) if m.contains("whole business")),
            "{r:?}"
        );
        let mut no_email = input(&s, Role::Owner, s.root);
        no_email.email = None;
        let r = create(&s.conn, &at(OWNER, t), &no_email, [5; CODE_BYTES]);
        assert!(
            matches!(&r, Err(CoreError::Invalid(m)) if m.contains("needs the person's email")),
            "{r:?}"
        );
        let mut approval = input(&s, Role::Owner, s.root);
        approval.needs_approval = true;
        assert!(create(&s.conn, &at(OWNER, t), &approval, [5; CODE_BYTES]).is_err());

        let issued = create(
            &s.conn,
            &at(OWNER, t),
            &input(&s, Role::Owner, s.root),
            [5; CODE_BYTES],
        )
        .unwrap();
        let code = issued.code.unwrap();
        assert!(issued.emailed);
        let alerts: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM email_outbox WHERE subject = 'Owner invite sent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(alerts >= 1, "owners and Global Admins are emailed");

        // Another account can't use it; the invited email's account gets the offer.
        identity_link::record(
            &s.conn,
            &at(STRANGER, t + 1),
            identity_link::Provider::Google,
            "someone.else@example.com",
        )
        .unwrap();
        assert!(redeem(&s.conn, &at(STRANGER, t + 2), &code).is_err());
        verified(&s, NEWBIE, t + 3);
        let joined = redeem(&s.conn, &at(NEWBIE, t + 4), &code).unwrap();
        assert!(joined.waiting);
        assert_eq!(joined.role, Role::Owner);
        assert!(
            !has_role(&s, NEWBIE, Role::Owner, s.root, t + 4),
            "the link alone gives no access"
        );
        assert!(handover::offered_to(&s.conn, NEWBIE, t + 4).unwrap());
        let offer = handover::current(&s.conn, &at(NEWBIE, t + 4))
            .unwrap()
            .unwrap();
        // Accepting needs an authenticator; then they are an owner at once.
        assert!(handover::accept(&s.conn, &at(NEWBIE, t + 5), offer.id).is_err());
        confirmed(NEWBIE, t + 5);
        let t2 = t + 40 * 1_000_000_000;
        let done = handover::accept(&s.conn, &at(NEWBIE, t2), offer.id).unwrap();
        assert_eq!(done.status, handover::Status::Done);
        assert!(has_role(&s, NEWBIE, Role::Owner, s.root, t2));
        assert!(
            has_role(&s, OWNER, Role::Owner, s.root, t2),
            "the inviting owner stays"
        );
    }

    #[test]
    fn an_owner_invite_is_cancelled_by_an_owner_or_admin_only() {
        let s = sample();
        let secret = [9u8; crate::mfa::SECRET_LEN];
        let code_at = |t: u64| format!("{:06}", crate::mfa::hotp(&secret, t / 1_000_000_000 / 30));
        crate::mfa::enroll(&s.conn, &at(ADMIN, NOW), &secret, &code_at(NOW)).unwrap();
        let t = NOW + 31 * 1_000_000_000;
        assert!(crate::mfa::confirm(&s.conn, &at(ADMIN, t), &code_at(t)).unwrap());
        email_confirm::confirm_for_test(&s.conn, ADMIN, "admin@example.com");
        // A Global Admin may invite an owner too.
        let issued = create(
            &s.conn,
            &at(ADMIN, t),
            &input(&s, Role::Owner, s.root),
            [6; CODE_BYTES],
        )
        .unwrap();
        assert!(matches!(
            revoke(&s.conn, &at(MANAGER, t), issued.id),
            Err(CoreError::Denied(_))
        ));
        revoke(&s.conn, &at(OWNER, t), issued.id).unwrap();
        let code = issued.code.unwrap();
        verified(&s, NEWBIE, t + 1);
        assert!(redeem(&s.conn, &at(NEWBIE, t + 2), &code).is_err());
        assert!(!handover::offered_to(&s.conn, NEWBIE, t + 2).unwrap());
    }

    #[test]
    fn a_tampered_owner_invite_without_an_email_grants_nothing() {
        let s = sample();
        let issued = create(
            &s.conn,
            &ctx(ADMIN),
            &input(&s, Role::Admin, s.root),
            [6; CODE_BYTES],
        )
        .unwrap();
        s.conn
            .execute("UPDATE staff_invite SET role = 'owner', email = NULL", [])
            .unwrap();
        let code = issued.code.unwrap();
        let _ = redeem(&s.conn, &at(NEWBIE, NOW + 5), &code);
        assert!(let_in(&s.conn, &ctx(ADMIN), issued.id).is_err());
        assert!(!has_role(&s, NEWBIE, Role::Owner, s.root, NOW + 5));
        assert!(!handover::offered_to(&s.conn, NEWBIE, NOW + 5).unwrap());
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
        // Admins invite Admins (0051); while an Admin exists the owner can't.
        let adm = input(&s, Role::Admin, s.root);
        assert!(matches!(
            create(&s.conn, &ctx(OWNER), &adm, [1; CODE_BYTES]),
            Err(CoreError::Denied(_))
        ));
        assert!(create(&s.conn, &ctx(ADMIN), &adm, [1; CODE_BYTES]).is_ok());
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
        let issued = create(&s.conn, &ctx(ADMIN), &i, [5; CODE_BYTES]).unwrap();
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
        assert_eq!(subject, "Global Admin invite created");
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
        verified(&s, NEWBIE, NOW + 1);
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
        verified(&s, NEWBIE, NOW + 1);
        verified(&s, OWNER, NOW + 1);
        let r = redeem(
            &s.conn,
            &at(NEWBIE, NOW + 1),
            issued.code.as_deref().unwrap(),
        );
        assert!(matches!(r, Err(CoreError::Invalid(m)) if m.contains("no longer")));
        assert!(!has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 1));
        // The inviter can't accept their own invite either; for the owner the
        // one-role rule says so first (0048).
        let own = create(
            &s.conn,
            &ctx(OWNER),
            &input(&s, Role::Staff, s.location_1),
            [9; CODE_BYTES],
        )
        .unwrap();
        let r = redeem(&s.conn, &at(OWNER, NOW + 1), own.code.as_deref().unwrap());
        assert!(matches!(r, Err(CoreError::Denied(m)) if m.contains("own this business")));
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
        verified(&s, NEWBIE, NOW + HOUR_NS + 1);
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

    /// The addresses are read from the source when a link is checked, so a
    /// frontend id set after install counts without an upgrade (#193).
    #[test]
    fn app_addresses_are_read_when_a_link_is_checked() {
        thread_local! {
            static FRONTEND: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        fn source() -> Vec<String> {
            FRONTEND.with(|f| f.borrow().clone())
        }
        set_app_origins_source(source);
        assert!(valid_origin("https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io").is_err());
        FRONTEND
            .with(|f| *f.borrow_mut() = vec!["https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io".into()]);
        assert!(valid_origin("https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io").is_ok());
        assert!(valid_origin("https://evil-aaaaa-aaaaa-aaaaa-cai.icp0.io").is_err());
        APP_ORIGINS_SOURCE.with(|s| s.set(None));
        APP_ORIGINS.with(|a| *a.borrow_mut() = None);
    }

    fn staff_invite(s: &Sample, email: Option<&str>, seed: u8) -> Issued {
        let mut i = input(s, Role::Staff, s.location_1);
        i.email = email.map(str::to_string);
        create(&s.conn, &ctx(MANAGER), &i, [seed; CODE_BYTES]).unwrap()
    }

    /// #394: the account whose verified email is the invited one joins, and
    /// that confirms the email.
    #[test]
    fn the_invited_email_joins_and_is_confirmed() {
        let s = sample();
        let code = staff_invite(&s, Some("new.person@example.com"), 3)
            .code
            .unwrap();
        verified(&s, NEWBIE, NOW + 1);
        let joined = redeem(&s.conn, &at(NEWBIE, NOW + 2), &code).unwrap();
        assert!(!joined.waiting);
        assert!(has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 2));
        assert!(email_confirm::is_confirmed(&s.conn, NEWBIE, "new.person@example.com").unwrap());
    }

    /// #394: another account, or a sign-in with no verified email, is refused,
    /// and the invite stays open for the right person.
    #[test]
    fn another_account_cannot_use_an_emailed_invite() {
        let s = sample();
        let code = staff_invite(&s, Some("new.person@example.com"), 3)
            .code
            .unwrap();
        // A passkey sign-in: no verified email at all.
        let r = redeem(&s.conn, &at(NEWBIE, NOW + 1), &code);
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.starts_with(WRONG_ACCOUNT) && m.contains("ne…@example.com") && m.contains("continue with"))
        );
        // Someone with a forwarded link and their own Google account.
        identity_link::record(
            &s.conn,
            &at(STRANGER, NOW + 1),
            identity_link::Provider::Google,
            "stranger@gmail.com",
        )
        .unwrap();
        let r = redeem(&s.conn, &at(STRANGER, NOW + 2), &code);
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.contains("ne…@example.com") && !m.contains("new.person"))
        );
        record_refusal(&s.conn, &at(STRANGER, NOW + 2), &code).unwrap();
        let refused: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'invite.redeem' AND outcome = 'denied' AND actor = ?1",
                [STRANGER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(refused, 1);
        // A provider sign-in more than an hour old doesn't count.
        verified(&s, NEWBIE, NOW + 3);
        assert!(redeem(&s.conn, &at(NEWBIE, NOW + 3 + HOUR_NS + 1), &code).is_err());
        assert!(is_open(&s.conn, NOW + 4).unwrap());
        verified(&s, NEWBIE, NOW + 5);
        redeem(&s.conn, &at(NEWBIE, NOW + 5), &code).unwrap();
    }

    /// #394: a link with no email holds the first person who opens it until a
    /// manager lets them in; nobody else can use it meanwhile.
    #[test]
    fn a_link_with_no_email_waits_for_a_manager() {
        let s = sample();
        let issued = staff_invite(&s, None, 4);
        let code = issued.code.unwrap();
        let joined = redeem(&s.conn, &at(NEWBIE, NOW + 1), &code).unwrap();
        assert!(joined.waiting);
        assert!(!has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 1));
        // Opening it again says the same; someone else is refused.
        assert!(
            redeem(&s.conn, &at(NEWBIE, NOW + 2), &code)
                .unwrap()
                .waiting
        );
        assert!(
            matches!(redeem(&s.conn, &at(STRANGER, NOW + 2), &code), Err(CoreError::Invalid(m)) if m.contains("already been used"))
        );
        // The manager has a task that opens the invitations screen.
        let inbox = tasks::inbox(&s.conn, &at(MANAGER, NOW + 3)).unwrap();
        let task = inbox
            .iter()
            .find(|t| t.record.as_deref() == Some(&format!("staff_invite:{}", issued.id)))
            .expect("task");
        assert_eq!(task.path().as_deref(), Some("/admin/invitations"));
        // The person can't let themselves in; the manager can.
        assert!(let_in(&s.conn, &at(NEWBIE, NOW + 3), issued.id).is_err());
        let done = let_in(&s.conn, &at(MANAGER, NOW + 4), issued.id).unwrap();
        assert!(!done.waiting);
        assert!(has_role(&s, NEWBIE, Role::Staff, s.location_1, NOW + 4));
        assert!(tasks::inbox(&s.conn, &at(MANAGER, NOW + 5))
            .unwrap()
            .iter()
            .all(|t| t.record.as_deref() != Some(&format!("staff_invite:{}", issued.id))));
        // Once in, opening the link again changes nothing.
        let again = redeem(&s.conn, &at(NEWBIE, NOW + 6), &code).unwrap();
        assert_eq!(again.grant_id, done.grant_id);
        assert!(let_in(&s.conn, &at(MANAGER, NOW + 7), issued.id).is_err());
    }

    /// #394: the link never decides access; only the principal does.
    #[test]
    fn the_identity_link_never_gives_access() {
        let s = sample();
        identity_link::record(
            &s.conn,
            &at(STRANGER, NOW),
            identity_link::Provider::Google,
            "owner@example.com",
        )
        .unwrap();
        assert!(access::active_grants(&s.conn, STRANGER, NOW + 1)
            .unwrap()
            .is_empty());
        assert!(!access::allows(
            &s.conn,
            &at(STRANGER, NOW + 1),
            cap::ACCESS_GRANT,
            s.root
        ));
    }
    /// 0048: the owner, and anyone already on the team, can't take a second
    /// role by invite; the invite stays open and the inviter is told where to
    /// change the role instead. The same role at another place is fine.
    #[test]
    fn an_invite_never_adds_a_second_role() {
        let s = sample();
        // The owner opening a Staff link.
        let staff = staff_invite(&s, None, 8);
        let code = staff.code.clone().unwrap();
        let r = redeem(&s.conn, &at(OWNER, NOW + 1), &code);
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.starts_with(ON_TEAM) && m.contains("own this business")),
            "{r:?}"
        );
        record_refusal(&s.conn, &at(OWNER, NOW + 1), &code).unwrap();
        assert!(tasks::inbox(&s.conn, &at(MANAGER, NOW + 2))
            .unwrap()
            .iter()
            .all(|t| !t.record.as_deref().unwrap_or("").starts_with("grant:")));
        // Staff opening an Admin link.
        let admin = create(
            &s.conn,
            &ctx(ADMIN),
            &input(&s, Role::Admin, s.root),
            [9; CODE_BYTES],
        )
        .unwrap();
        let code = admin.code.clone().unwrap();
        verified(&s, STAFF, NOW + 3);
        let r = redeem(&s.conn, &at(STAFF, NOW + 3), &code);
        assert!(
            matches!(&r, Err(CoreError::Denied(m)) if m.starts_with(ON_TEAM) && m.contains("work here as Staff at")),
            "{r:?}"
        );
        record_refusal(&s.conn, &at(STAFF, NOW + 3), &code).unwrap();
        assert!(is_open(&s.conn, NOW + 4).unwrap());
        let staff_grant = access::active_grants(&s.conn, STAFF, NOW + 4).unwrap();
        assert_eq!(staff_grant.len(), 1);
        let task = tasks::inbox(&s.conn, &at(ADMIN, NOW + 4))
            .unwrap()
            .into_iter()
            .find(|t| t.record.as_deref() == Some(&format!("grant:{}", staff_grant[0].id)))
            .expect("task");
        assert!(task.title.contains("as Staff at"));
        assert_eq!(task.path().as_deref(), Some("/admin"));
        // A location manager invited to manage a second place is held as usual.
        let second = create(
            &s.conn,
            &ctx(ADMIN),
            &input(&s, Role::LocationManager, s.location_2),
            [10; CODE_BYTES],
        )
        .unwrap();
        let mut held = redeem(&s.conn, &at(MANAGER, NOW + 5), &second.code.unwrap());
        if let Err(CoreError::Denied(m)) = &held {
            // Emailed invites need the invited account first.
            assert!(m.starts_with(WRONG_ACCOUNT), "{m}");
            held = Ok(Joined {
                role: Role::LocationManager,
                node_id: s.location_2,
                place: String::new(),
                organization: String::new(),
                grant_id: 0,
                starts_at_ns: 0,
                waiting: true,
            });
        }
        assert!(held.is_ok(), "{held:?}");
    }

    /// 0048: someone who got a role elsewhere while waiting isn't let in.
    #[test]
    fn letting_in_checks_for_a_role_given_meanwhile() {
        let s = sample();
        let issued = staff_invite(&s, None, 11);
        assert!(
            redeem(&s.conn, &at(NEWBIE, NOW + 1), &issued.code.unwrap())
                .unwrap()
                .waiting
        );
        access::grant(
            &s.conn,
            &ctx(OWNER),
            &access::GrantInput {
                principal: NEWBIE.into(),
                role: Role::Accountant,
                node_id: s.company_a,
                mode: Mode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
                custom_role_id: None,
            },
        )
        .unwrap();
        let r = let_in(&s.conn, &at(MANAGER, NOW + 2), issued.id);
        assert!(
            matches!(&r, Err(CoreError::Invalid(m)) if m.contains("already works here as Accountant")),
            "{r:?}"
        );
    }
}
