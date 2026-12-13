//! Attachments on records and expiring share links (#80; decision 0003 #14,
//! design doc "Threats" #14).
//!
//! - **Attachments:** a stored file (#79) is attached to a journal or an invoice
//!   by someone who drafts in that company's books; anyone who reads the books
//!   there sees the list. Removing keeps the row for the audit trail.
//! - **Share links:** the accountant, the owner or the CPA picks some of a
//!   company's stored files and gets a link that works for 1 to 7 days (7 by
//!   default). Only the SHA-256 of its 32-byte code is kept. The person opening
//!   it signs in (any Internet Identity, no account needed) so the files canister
//!   can open the download to them alone. Every attempt is logged, allowed or
//!   not, and audited; a revoked or expired link downloads nothing.

use crate::access::{self, cap};
use crate::files::{self, FileRecord, TICKET_BYTES};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

pub const DEFAULT_DAYS: u32 = 7;
/// Decision 0003 #14: share links expire after 7 days.
pub const MAX_DAYS: u32 = 7;
pub const MAX_FILES: usize = 50;
const DAY_NS: u64 = 24 * 3600 * 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Journal,
    Invoice,
}

impl RecordKind {
    pub fn key(self) -> &'static str {
        match self {
            RecordKind::Journal => "journal",
            RecordKind::Invoice => "invoice",
        }
    }
}

/// The company a record belongs to.
fn record_company(conn: &Connection, kind: RecordKind, id: i64) -> CoreResult<i64> {
    let sql = match kind {
        RecordKind::Journal => "SELECT legal_entity_id FROM journal WHERE id = ?1",
        RecordKind::Invoice => "SELECT legal_entity_id FROM invoice WHERE id = ?1",
    };
    conn.query_row(sql, [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("{} {id}", kind.key())))
}

/// Is the node the company or one of its offices and locations?
fn in_company(conn: &Connection, node: i64, entity: i64) -> CoreResult<bool> {
    Ok(access::ancestors(conn, node)?.contains(&entity))
}

fn stored_file_of(conn: &Connection, file_id: i64, entity: i64) -> CoreResult<FileRecord> {
    let f = files::get(conn, file_id)?;
    if !f.stored {
        return Err(CoreError::Invalid(format!(
            "{} hasn't finished uploading",
            f.name
        )));
    }
    if !in_company(conn, f.node_id, entity)? {
        return Err(CoreError::Invalid(format!(
            "{} belongs to another company",
            f.name
        )));
    }
    Ok(f)
}

// -------------------------------------------------------------- attachments

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub id: i64,
    pub file: FileRecord,
    pub attached_by: String,
    pub attached_at_ns: u64,
}

/// Attaches a stored file of the record's company to a journal or invoice.
pub fn attach(
    conn: &Connection,
    ctx: &Ctx,
    file_id: i64,
    kind: RecordKind,
    record_id: i64,
) -> CoreResult<i64> {
    let entity = record_company(conn, kind, record_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    let f = stored_file_of(conn, file_id, entity)?;
    if !files::may_read(conn, ctx, &f)? {
        return Err(CoreError::Denied("you can't open that file".into()));
    }
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM attachment WHERE file_id = ?1 AND record_kind = ?2
             AND record_id = ?3 AND removed_at_ns IS NULL)",
        rusqlite::params![file_id, kind.key(), record_id],
        |r| r.get(0),
    )?;
    if exists {
        return Err(CoreError::Invalid("that file is already attached".into()));
    }
    conn.execute(
        "INSERT INTO attachment (file_id, record_kind, record_id, legal_entity_id, attached_by,
             attached_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            file_id,
            kind.key(),
            record_id,
            entity,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("attachment.add")
            .node(entity)
            .record(&format!("{}:{record_id}", kind.key()))
            .after(format!("file:{file_id}").as_bytes()),
    )?;
    Ok(id)
}

/// Removes an attachment (the row stays, marked removed).
pub fn detach(conn: &Connection, ctx: &Ctx, attachment_id: i64) -> CoreResult<()> {
    let (entity, kind, record, file, removed): (i64, String, i64, i64, Option<i64>) = conn
        .query_row(
            "SELECT legal_entity_id, record_kind, record_id, file_id, removed_at_ns
             FROM attachment WHERE id = ?1",
            [attachment_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("attachment {attachment_id}")))?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    if removed.is_some() {
        return Ok(());
    }
    conn.execute(
        "UPDATE attachment SET removed_by = ?2, removed_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![attachment_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("attachment.remove")
            .node(entity)
            .record(&format!("{kind}:{record}"))
            .before(format!("file:{file}").as_bytes()),
    )?;
    Ok(())
}

/// A record's attachments, oldest first.
pub fn attachments(
    conn: &Connection,
    ctx: &Ctx,
    kind: RecordKind,
    record_id: i64,
) -> CoreResult<Vec<Attachment>> {
    let entity = record_company(conn, kind, record_id)?;
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let rows: Vec<(i64, i64, String, i64)> = conn
        .prepare_cached(
            "SELECT id, file_id, attached_by, attached_at_ns FROM attachment
             WHERE record_kind = ?1 AND record_id = ?2 AND removed_at_ns IS NULL ORDER BY id",
        )?
        .query_map(rusqlite::params![kind.key(), record_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(id, file, by, at)| {
            Ok(Attachment {
                id,
                file: files::get(conn, file)?,
                attached_by: by,
                attached_at_ns: at as u64,
            })
        })
        .collect()
}

/// A company's stored files (at the company or any of its places), newest
/// first, for picking attachments and share links. Needs `ledger.read` there.
pub fn company_files(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    before_id: Option<i64>,
    limit: u32,
) -> CoreResult<Vec<FileRecord>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT f.id FROM file f JOIN node n ON n.id = f.node_id
             WHERE f.status = 'stored' AND (n.id = ?1 OR n.legal_entity_id = ?1) AND f.id < ?2
             ORDER BY f.id DESC LIMIT ?3",
        )?
        .query_map(
            rusqlite::params![entity, before_id.unwrap_or(i64::MAX), limit.clamp(1, 200)],
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| files::get(conn, id)).collect()
}

// -------------------------------------------------------------- share links

fn code_hash(code_hex: &str) -> [u8; 32] {
    Sha256::digest(code_hex.trim().to_ascii_lowercase().as_bytes()).into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The link, as `https://<origin>/share#<code>`.
pub fn link_url(app_origin: &str, code: &[u8; 32]) -> String {
    format!("{}/share#{}", app_origin.trim_end_matches('/'), hex(code))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLink {
    pub legal_entity_id: i64,
    pub label: String,
    pub file_ids: Vec<i64>,
    /// 1 to 7; `None` is 7.
    pub days: Option<u32>,
}

/// Creates a share link for some of a company's stored files. `code` is 32
/// random bytes from the canister; only its hash is kept.
pub fn create_link(
    conn: &Connection,
    ctx: &Ctx,
    l: &NewLink,
    code: &[u8; 32],
    app_origin: &str,
) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::FILES_SHARE, l.legal_entity_id)?;
    crate::invitations::valid_origin(app_origin)?;
    let label = l.label.trim();
    if label.is_empty() || label.chars().count() > 120 {
        return Err(CoreError::Invalid(
            "name the link (up to 120 characters), like \"2026 tax files\"".into(),
        ));
    }
    let days = l.days.unwrap_or(DEFAULT_DAYS);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(CoreError::Invalid(format!(
            "a link works for 1 to {MAX_DAYS} days"
        )));
    }
    let mut ids = l.file_ids.clone();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_FILES {
        return Err(CoreError::Invalid(format!("pick 1 to {MAX_FILES} files")));
    }
    for &f in &ids {
        let file = stored_file_of(conn, f, l.legal_entity_id)?;
        if !files::may_read(conn, ctx, &file)? {
            return Err(CoreError::Denied(format!("you can't open {}", file.name)));
        }
    }
    let expires = ctx.now_ns + days as u64 * DAY_NS;
    conn.execute(
        "INSERT INTO share_link (legal_entity_id, code_sha256, label, created_by, created_at_ns,
             expires_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            l.legal_entity_id,
            code_hash(&hex(code)).to_vec(),
            label,
            &ctx.actor,
            ctx.now_ns as i64,
            expires as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    for &f in &ids {
        conn.execute(
            "INSERT INTO share_link_file (link_id, file_id) VALUES (?1, ?2)",
            (id, f),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("share.create")
            .node(l.legal_entity_id)
            .record(&format!("share:{id}"))
            .after(format!("{label}|{days}|{ids:?}").as_bytes()),
    )?;
    Ok(id)
}

fn link_entity(conn: &Connection, link_id: i64) -> CoreResult<i64> {
    conn.query_row(
        "SELECT legal_entity_id FROM share_link WHERE id = ?1",
        [link_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("share link {link_id}")))
}

/// Stops a link at once.
pub fn revoke_link(conn: &Connection, ctx: &Ctx, link_id: i64) -> CoreResult<()> {
    let entity = link_entity(conn, link_id)?;
    access::authorize(conn, ctx, cap::FILES_SHARE, entity)?;
    let n = conn.execute(
        "UPDATE share_link SET revoked_by = ?2, revoked_at_ns = ?3
         WHERE id = ?1 AND revoked_at_ns IS NULL",
        rusqlite::params![link_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    if n > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("share.revoke")
                .node(entity)
                .record(&format!("share:{link_id}")),
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Active,
    Expired,
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: i64,
    pub label: String,
    pub created_by: String,
    pub created_at_ns: u64,
    pub expires_at_ns: u64,
    pub state: LinkState,
    pub files: Vec<(i64, String)>,
    pub downloads: u32,
    pub refused: u32,
}

fn state(now: u64, expires: u64, revoked: Option<i64>) -> LinkState {
    if revoked.is_some() {
        LinkState::Revoked
    } else if now >= expires {
        LinkState::Expired
    } else {
        LinkState::Active
    }
}

fn link_files(conn: &Connection, link_id: i64) -> CoreResult<Vec<FileRecord>> {
    let ids: Vec<i64> = conn
        .prepare_cached("SELECT file_id FROM share_link_file WHERE link_id = ?1 ORDER BY file_id")?
        .query_map([link_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| files::get(conn, id)).collect()
}

/// A company's share links, newest first (up to 100).
pub fn list_links(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Link>> {
    access::authorize(conn, ctx, cap::FILES_SHARE, entity)?;
    let rows: Vec<(i64, String, String, i64, i64, Option<i64>)> = conn
        .prepare_cached(
            "SELECT id, label, created_by, created_at_ns, expires_at_ns, revoked_at_ns
             FROM share_link WHERE legal_entity_id = ?1 ORDER BY id DESC LIMIT 100",
        )?
        .query_map([entity], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(id, label, by, at, expires, revoked)| {
            let (downloads, refused): (u32, u32) = conn.query_row(
                "SELECT COALESCE(SUM(outcome = 'downloaded'), 0), COALESCE(SUM(outcome <> 'downloaded'), 0)
                 FROM share_access WHERE link_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(Link {
                id,
                label,
                created_by: by,
                created_at_ns: at as u64,
                expires_at_ns: expires as u64,
                state: state(ctx.now_ns, expires as u64, revoked),
                files: link_files(conn, id)?
                    .into_iter()
                    .map(|f| (f.id, f.name))
                    .collect(),
                downloads,
                refused,
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Downloaded,
    Expired,
    Revoked,
    NotInLink,
}

impl Outcome {
    fn key(self) -> &'static str {
        match self {
            Outcome::Downloaded => "downloaded",
            Outcome::Expired => "expired",
            Outcome::Revoked => "revoked",
            Outcome::NotInLink => "not_in_link",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "downloaded" => Outcome::Downloaded,
            "expired" => Outcome::Expired,
            "revoked" => Outcome::Revoked,
            _ => Outcome::NotInLink,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRow {
    pub file_name: Option<String>,
    pub principal: String,
    pub outcome: Outcome,
    pub at_ns: u64,
}

/// Every attempt through a link, newest first (up to 500).
pub fn link_log(conn: &Connection, ctx: &Ctx, link_id: i64) -> CoreResult<Vec<AccessRow>> {
    let entity = link_entity(conn, link_id)?;
    access::authorize(conn, ctx, cap::FILES_SHARE, entity)?;
    let rows = conn
        .prepare_cached(
            "SELECT f.name, a.principal, a.outcome, a.at_ns FROM share_access a
             LEFT JOIN file f ON f.id = a.file_id
             WHERE a.link_id = ?1 ORDER BY a.id DESC LIMIT 500",
        )?
        .query_map([link_id], |r| {
            Ok(AccessRow {
                file_name: r.get(0)?,
                principal: r.get(1)?,
                outcome: Outcome::from_key(&r.get::<_, String>(2)?),
                at_ns: r.get::<_, i64>(3)? as u64,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// What the link's holder sees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub company_name: String,
    pub label: String,
    pub expires_at_ns: u64,
    pub files: Vec<FileRecord>,
}

fn unknown() -> CoreError {
    CoreError::NotFound("this link isn't valid".into())
}

fn find(conn: &Connection, code_hex: &str) -> CoreResult<(i64, i64, String, i64, Option<i64>)> {
    let code = code_hex.trim();
    if code.len() != 64 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(unknown());
    }
    conn.query_row(
        "SELECT id, legal_entity_id, label, expires_at_ns, revoked_at_ns FROM share_link
         WHERE code_sha256 = ?1",
        [code_hash(code).to_vec()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .optional()?
    .ok_or_else(unknown)
}

/// The files behind a link, for whoever holds it. Expired and revoked links
/// answer that they no longer work, and show nothing.
pub fn view(conn: &Connection, code_hex: &str, now_ns: u64) -> CoreResult<Shared> {
    let (id, entity, label, expires, revoked) = find(conn, code_hex)?;
    match state(now_ns, expires as u64, revoked) {
        LinkState::Active => {}
        LinkState::Expired => return Err(CoreError::Invalid("this link has expired".into())),
        LinkState::Revoked => return Err(CoreError::Invalid("this link was turned off".into())),
    }
    let company_name: String =
        conn.query_row("SELECT name FROM node WHERE id = ?1", [entity], |r| {
            r.get(0)
        })?;
    Ok(Shared {
        company_name,
        label,
        expires_at_ns: expires as u64,
        files: link_files(conn, id)?,
    })
}

/// A download through a link: the signed-in holder gets a normal five-minute
/// download ticket for one of its files. Refusals (expired, revoked, a file not
/// in the link) are returned as `Ok(Err(..))` so the attempt is logged and
/// committed; unknown codes are refused outright.
pub fn download(
    conn: &Connection,
    ctx: &Ctx,
    code_hex: &str,
    file_id: i64,
    random: [u8; TICKET_BYTES],
) -> CoreResult<Result<files::Ticket, String>> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied(
            "sign in to download; no account is needed".into(),
        ));
    }
    let (id, entity, _, expires, revoked) = find(conn, code_hex)?;
    let in_link: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM share_link_file WHERE link_id = ?1 AND file_id = ?2)",
        (id, file_id),
        |r| r.get(0),
    )?;
    let outcome = match state(ctx.now_ns, expires as u64, revoked) {
        LinkState::Revoked => Outcome::Revoked,
        LinkState::Expired => Outcome::Expired,
        LinkState::Active if !in_link => Outcome::NotInLink,
        LinkState::Active => Outcome::Downloaded,
    };
    conn.execute(
        "INSERT INTO share_access (link_id, file_id, principal, outcome, at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            id,
            in_link.then_some(file_id),
            &ctx.actor,
            outcome.key(),
            ctx.now_ns as i64
        ],
    )?;
    let ev = if outcome == Outcome::Downloaded {
        audit::Event::ok("share.download")
    } else {
        audit::Event::denied("share.download")
    };
    audit::record(
        conn,
        ctx,
        &ev.node(entity)
            .record(&format!("share:{id}"))
            .after(format!("file:{file_id}|{}", outcome.key()).as_bytes()),
    )?;
    match outcome {
        Outcome::Revoked => return Ok(Err("this link was turned off".into())),
        Outcome::Expired => return Ok(Err("this link has expired".into())),
        Outcome::NotInLink => return Ok(Err("that file isn't in this link".into())),
        Outcome::Downloaded => {}
    }
    let f = files::get(conn, file_id)?;
    files::issue_ticket(conn, ctx, &f, files::Purpose::Download, random).map(Ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    const ORIGIN: &str = "https://abcde-aaaaa-aaaaa-aaaaa-cai.icp0.io";
    const CODE: [u8; 32] = [3; 32];
    const VISITOR: &str = "visitor-principal";

    fn stored_file(s: &Sample, node: i64, name: &str) -> i64 {
        s.conn
            .execute(
                "INSERT INTO file (owner_principal, node_id, kind, name, mime, size, sha256, status,
                     created_at_ns)
                 VALUES (?1, ?2, 'document', ?3, 'application/pdf', 10, ?4, 'stored', 1)",
                rusqlite::params![ACCOUNTANT, node, name, vec![name.len() as u8; 32]],
            )
            .unwrap();
        s.conn.last_insert_rowid()
    }

    fn link(s: &Sample, files: Vec<i64>, days: Option<u32>) -> CoreResult<i64> {
        create_link(
            &s.conn,
            &ctx(ACCOUNTANT),
            &NewLink {
                legal_entity_id: s.company_a,
                label: "2026 tax files".into(),
                file_ids: files,
                days,
            },
            &CODE,
            ORIGIN,
        )
    }

    fn at(actor: &str, now: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now,
        }
    }

    #[test]
    fn a_link_downloads_for_seven_days_then_nothing() {
        let s = sample();
        let f = stored_file(&s, s.location_1, "bank.pdf");
        let id = link(&s, vec![f], None).unwrap();
        let code = hex(&CODE);
        let shared = view(&s.conn, &code, NOW).unwrap();
        assert_eq!(shared.files[0].name, "bank.pdf");
        assert!(download(&s.conn, &at(VISITOR, NOW), &code, f, [1; 32])
            .unwrap()
            .is_ok());
        let later = NOW + 7 * DAY_NS;
        assert!(view(&s.conn, &code, later).is_err());
        assert_eq!(
            download(&s.conn, &at(VISITOR, later), &code, f, [2; 32]).unwrap(),
            Err("this link has expired".into())
        );
        let log = link_log(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].outcome, Outcome::Expired);
        assert_eq!(log[1].outcome, Outcome::Downloaded);
    }

    #[test]
    fn a_revoked_link_downloads_nothing_and_logs_the_attempt() {
        let s = sample();
        let f = stored_file(&s, s.company_a, "ledger.pdf");
        let id = link(&s, vec![f], Some(3)).unwrap();
        revoke_link(&s.conn, &ctx(OWNER), id).unwrap();
        let code = hex(&CODE);
        assert!(view(&s.conn, &code, NOW).is_err());
        assert_eq!(
            download(&s.conn, &at(VISITOR, NOW), &code, f, [1; 32]).unwrap(),
            Err("this link was turned off".into())
        );
        let links = list_links(&s.conn, &ctx(CPA), s.company_a).unwrap();
        assert_eq!(links[0].state, LinkState::Revoked);
        assert_eq!((links[0].downloads, links[0].refused), (0, 1));
        // No ticket was issued.
        let tickets: i64 = s
            .conn
            .query_row("SELECT count(*) FROM file_ticket", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tickets, 0);
    }

    #[test]
    fn links_are_checked() {
        let s = sample();
        let f = stored_file(&s, s.location_1, "a.pdf");
        let other = stored_file(&s, s.location_3, "b.pdf");
        assert!(link(&s, vec![f], Some(8)).is_err(), "over 7 days");
        assert!(link(&s, vec![], None).is_err());
        assert!(
            link(&s, vec![other], None).is_err(),
            "another company's file"
        );
        assert!(matches!(
            create_link(
                &s.conn,
                &ctx(STAFF),
                &NewLink {
                    legal_entity_id: s.company_a,
                    label: "x".into(),
                    file_ids: vec![f],
                    days: None
                },
                &CODE,
                ORIGIN
            ),
            Err(CoreError::Denied(_))
        ));
        link(&s, vec![f], None).unwrap();
        let code = hex(&CODE);
        assert!(view(&s.conn, &"0".repeat(64), NOW).is_err());
        assert!(download(&s.conn, &at(access::ANONYMOUS, NOW), &code, f, [1; 32]).is_err());
        assert_eq!(
            download(&s.conn, &at(VISITOR, NOW), &code, other, [1; 32]).unwrap(),
            Err("that file isn't in this link".into())
        );
    }

    #[test]
    fn attachments_on_journals_and_invoices() {
        let s = sample();
        let f = stored_file(&s, s.location_1, "receipt.pdf");
        let other = stored_file(&s, s.location_3, "b.pdf");
        let journal: i64 = {
            let accounts =
                crate::ledger::list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap();
            let code = |c: &str| accounts.iter().find(|a| a.code == c).unwrap().id;
            let line = |a, d, c| crate::ledger::LineInput {
                account_id: a,
                unit_id: s.location_1,
                debit_cents: d,
                credit_cents: c,
                memo: String::new(),
                business_line_id: None,
                program_id: None,
            };
            crate::ledger::create_journal(
                &s.conn,
                &ctx(ACCOUNTANT),
                &crate::ledger::JournalInput {
                    legal_entity_id: s.company_a,
                    entry_date: "2026-11-15".into(),
                    memo: "Supplies".into(),
                    lines: vec![line(code("6200"), 1000, 0), line(code("1000"), 0, 1000)],
                    submit: false,
                },
            )
            .unwrap()
        };
        let a = attach(&s.conn, &ctx(ACCOUNTANT), f, RecordKind::Journal, journal).unwrap();
        assert!(attach(&s.conn, &ctx(ACCOUNTANT), f, RecordKind::Journal, journal).is_err());
        assert!(attach(
            &s.conn,
            &ctx(ACCOUNTANT),
            other,
            RecordKind::Journal,
            journal
        )
        .is_err());
        assert!(attach(&s.conn, &ctx(CPA), f, RecordKind::Journal, journal).is_err());
        let list = attachments(&s.conn, &ctx(CPA), RecordKind::Journal, journal).unwrap();
        assert_eq!(list[0].file.name, "receipt.pdf");
        detach(&s.conn, &ctx(ACCOUNTANT), a).unwrap();
        assert!(
            attachments(&s.conn, &ctx(CPA), RecordKind::Journal, journal)
                .unwrap()
                .is_empty()
        );
        assert!(attachments(&s.conn, &ctx(STAFF), RecordKind::Journal, journal).is_err());
        assert_eq!(
            company_files(&s.conn, &ctx(CPA), s.company_a, None, 50)
                .unwrap()
                .len(),
            1
        );
    }
}
