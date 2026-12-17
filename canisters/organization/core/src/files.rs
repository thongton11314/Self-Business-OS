//! Files and their tickets (#79; decision 0017 #2, design doc module 14).
//!
//! The bytes of receipts and documents live in the organization's own files
//! canister. This module keeps the record of each file (who uploaded it, where,
//! its size and SHA-256) and issues the tickets the files canister needs:
//!
//! - An upload ticket lets the signed-in uploader send one declared file. The
//!   browser shrinks photos first, so an image is capped far below other files.
//! - A download ticket is issued only to someone who may read the file: its
//!   uploader, or someone who can read the books at its place (`ledger.read`).
//!   Staff never get another person's receipt.
//!
//! Tickets are 32 random bytes, valid for five minutes and used once. Only their
//! SHA-256 is stored. The files canister redeems a ticket here (an inter-canister
//! call the canister layer limits to that canister) before it takes or serves
//! any bytes. Every ticket and every stored file is audited.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

pub const TICKET_BYTES: usize = 32;
pub const TICKET_TTL_NS: u64 = 5 * 60 * 1_000_000_000;
/// Uploads go in chunks of this size; only the last may be shorter.
pub const CHUNK_BYTES: u64 = 1024 * 1024;
/// Largest file (a PDF, say).
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Largest image. The browser shrinks photos to about 200 KB before upload.
pub const MAX_IMAGE_BYTES: u64 = 400 * 1024;
pub const MAX_NAME_LEN: usize = 120;
/// Upload tickets per person per hour (stops cycle drain).
pub const MAX_UPLOADS_PER_HOUR: i64 = 60;
const HOUR_NS: u64 = 3_600 * 1_000_000_000;
/// Storage one person may fill, and the whole organization (#200). Stored files
/// count, and uploads started in the last day; the files canister drops an
/// upload left unfinished for a day.
pub const PERSON_QUOTA_BYTES: i64 = 2 * 1024 * 1024 * 1024;
pub const ORG_QUOTA_BYTES: i64 = 20 * 1024 * 1024 * 1024;
pub const UNFINISHED_UPLOAD_NS: u64 = 24 * HOUR_NS;

pub const IMAGE_TYPES: &[&str] = &["image/jpeg", "image/png", "image/webp"];
pub const OTHER_TYPES: &[&str] = &["application/pdf"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Receipt,
    Document,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Receipt => "receipt",
            Kind::Document => "document",
        }
    }
    fn from_key(k: &str) -> Kind {
        if k == "document" {
            Kind::Document
        } else {
            Kind::Receipt
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Upload,
    Download,
}

impl Purpose {
    fn key(self) -> &'static str {
        match self {
            Purpose::Upload => "upload",
            Purpose::Download => "download",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadRequest {
    pub node_id: i64,
    pub kind: Kind,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRecord {
    pub id: i64,
    pub owner: String,
    pub node_id: i64,
    pub kind: Kind,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
    pub stored: bool,
    pub created_at_ns: u64,
}

/// What the caller takes to the files canister. `ticket` is empty when the same
/// file is already stored (nothing to upload).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub file_id: i64,
    pub ticket: Vec<u8>,
    pub expires_at_ns: u64,
    pub already_stored: bool,
}

/// What the files canister learns when it redeems a ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redeemed {
    pub file_id: i64,
    pub owner: String,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
}

fn digest(ticket: &[u8]) -> Vec<u8> {
    Sha256::digest(ticket).to_vec()
}

const SELECT: &str = "SELECT id, owner_principal, node_id, kind, name, mime, size, sha256,
        status, created_at_ns FROM file";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
    Ok(FileRecord {
        id: r.get(0)?,
        owner: r.get(1)?,
        node_id: r.get(2)?,
        kind: Kind::from_key(&r.get::<_, String>(3)?),
        name: r.get(4)?,
        mime: r.get(5)?,
        size: r.get::<_, i64>(6)? as u64,
        sha256: r.get(7)?,
        stored: r.get::<_, String>(8)? == "stored",
        created_at_ns: r.get::<_, i64>(9)? as u64,
    })
}

pub fn get(conn: &Connection, id: i64) -> CoreResult<FileRecord> {
    conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("file {id}")))
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

/// Checks a request against the size, type and name rules.
pub fn check(req: &UploadRequest) -> CoreResult<()> {
    let image = IMAGE_TYPES.contains(&req.mime.as_str());
    if !image && !OTHER_TYPES.contains(&req.mime.as_str()) {
        return Err(CoreError::Invalid(
            "upload a JPEG, PNG or WebP photo, or a PDF".into(),
        ));
    }
    if req.size == 0 {
        return Err(CoreError::Invalid("the file is empty".into()));
    }
    if image && req.size > MAX_IMAGE_BYTES {
        return Err(CoreError::Invalid(format!(
            "photos are shrunk to {} KB or less before upload",
            MAX_IMAGE_BYTES / 1024
        )));
    }
    if req.size > MAX_FILE_BYTES {
        return Err(CoreError::Invalid(format!(
            "a file is at most {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        )));
    }
    if req.sha256.len() != 32 {
        return Err(CoreError::Invalid("the SHA-256 is 32 bytes".into()));
    }
    let name = req.name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_LEN
        || name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
    {
        return Err(CoreError::Invalid(format!(
            "a file name is 1 to {MAX_NAME_LEN} characters, without slashes"
        )));
    }
    Ok(())
}

/// Issues a ticket to the caller for a file someone else already checked they
/// may have (share links, #80).
pub(crate) fn issue_ticket(
    conn: &Connection,
    ctx: &Ctx,
    file: &FileRecord,
    purpose: Purpose,
    random: [u8; TICKET_BYTES],
) -> CoreResult<Ticket> {
    issue(conn, ctx, file, purpose, random)
}

fn issue(
    conn: &Connection,
    ctx: &Ctx,
    file: &FileRecord,
    purpose: Purpose,
    random: [u8; TICKET_BYTES],
) -> CoreResult<Ticket> {
    let expires = ctx.now_ns + TICKET_TTL_NS;
    conn.execute(
        "INSERT INTO file_ticket (hash, file_id, principal, purpose, created_at_ns, expires_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            digest(&random),
            file.id,
            &ctx.actor,
            purpose.key(),
            ctx.now_ns as i64,
            expires as i64
        ],
    )?;
    if !(purpose == Purpose::Download && is_picture(conn, file.id)?) {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok(match purpose {
                Purpose::Upload => "file.upload_ticket",
                Purpose::Download => "file.download_ticket",
            })
            .node(file.node_id)
            .record(&format!("file:{}", file.id)),
        )?;
    }
    Ok(Ticket {
        file_id: file.id,
        ticket: random.to_vec(),
        expires_at_ns: expires,
        already_stored: false,
    })
}

/// Asks to upload a file at a place the caller can see. The same file (same
/// uploader and SHA-256) already stored is returned without a ticket; one left
/// half-uploaded gets a fresh ticket so the upload resumes.
pub fn request_upload(
    conn: &Connection,
    ctx: &Ctx,
    req: &UploadRequest,
    random: [u8; TICKET_BYTES],
) -> CoreResult<Ticket> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::ORG_READ, req.node_id)?;
    check(req)?;
    let recent: i64 = conn.query_row(
        "SELECT count(*) FROM file_ticket WHERE principal = ?1 AND purpose = 'upload'
             AND created_at_ns >= ?2",
        rusqlite::params![&ctx.actor, ctx.now_ns.saturating_sub(HOUR_NS) as i64],
        |r| r.get(0),
    )?;
    if recent >= MAX_UPLOADS_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many uploads this hour; try again later".into(),
        ));
    }
    let same: Option<FileRecord> = conn
        .query_row(
            &format!(
                "{SELECT} WHERE owner_principal = ?1 AND sha256 = ?2 AND size = ?3
                 ORDER BY status DESC, id LIMIT 1"
            ),
            rusqlite::params![&ctx.actor, &req.sha256, req.size as i64],
            row,
        )
        .optional()?;
    if let Some(f) = same {
        if f.stored {
            return Ok(Ticket {
                file_id: f.id,
                ticket: Vec::new(),
                expires_at_ns: 0,
                already_stored: true,
            });
        }
        return issue(conn, ctx, &f, Purpose::Upload, random);
    }
    let used = |who: Option<&str>| -> CoreResult<i64> {
        Ok(conn.query_row(
            "SELECT coalesce(sum(size), 0) FROM file
             WHERE (?1 IS NULL OR owner_principal = ?1)
               AND (status = 'stored' OR created_at_ns > ?2)",
            rusqlite::params![who, ctx.now_ns.saturating_sub(UNFINISHED_UPLOAD_NS) as i64],
            |r| r.get(0),
        )?)
    };
    if used(Some(&ctx.actor))? + req.size as i64 > PERSON_QUOTA_BYTES {
        return Err(CoreError::Invalid(
            "you have reached the 2 GiB of file storage one person may use".into(),
        ));
    }
    if used(None)? + req.size as i64 > ORG_QUOTA_BYTES {
        return Err(CoreError::Invalid(
            "the business has reached its 20 GiB of file storage; tell the owner".into(),
        ));
    }
    conn.execute(
        "INSERT INTO file (owner_principal, node_id, kind, name, mime, size, sha256, status,
             created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
        rusqlite::params![
            &ctx.actor,
            req.node_id,
            req.kind.key(),
            req.name.trim(),
            &req.mime,
            req.size as i64,
            &req.sha256,
            ctx.now_ns as i64
        ],
    )?;
    let f = get(conn, conn.last_insert_rowid())?;
    issue(conn, ctx, &f, Purpose::Upload, random)
}

/// May the caller read this file? Its uploader, someone who reads the books at
/// its place or above it (an accountant at its company, say), or a reviewer of
/// a claim it is the receipt for. A profile picture: whoever sees its person.
pub fn may_read(conn: &Connection, ctx: &Ctx, f: &FileRecord) -> CoreResult<bool> {
    if f.owner == ctx.actor {
        return Ok(true);
    }
    // A profile picture follows its person, not the place it was uploaded (#389).
    if let Some(ok) = crate::people::picture_readable(conn, ctx, f.id)? {
        return Ok(ok);
    }
    // An onboarding upload (photo ID, work permit) is HR's and the person's
    // alone, whatever the place's books readers may see (#588).
    if let Some(ok) = crate::hr_docs::may_read_upload(conn, ctx, f.id)? {
        return Ok(ok);
    }
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let anc = access::ancestors(conn, f.node_id)?;
    if (0..anc.len()).any(|i| access::grants_allow(&grants, cap::LEDGER_READ, &anc[i..])) {
        return Ok(true);
    }
    crate::claims::may_read_receipt(conn, ctx, f.id)
}

/// Is this file someone's profile picture? Showing a face isn't opening a
/// document: the app downloads it on every page load, so its downloads aren't
/// audited (two rows per load filled the trail, #482). Setting or changing a
/// picture, and every other file's downloads, still are.
fn is_picture(conn: &Connection, file_id: i64) -> CoreResult<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM person WHERE picture_file_id = ?1 LIMIT 1")?
        .exists([file_id])?)
}

/// Asks to download a stored file.
pub fn request_download(
    conn: &Connection,
    ctx: &Ctx,
    file_id: i64,
    random: [u8; TICKET_BYTES],
) -> CoreResult<Ticket> {
    signed_in(ctx)?;
    let f = get(conn, file_id)?;
    if !may_read(conn, ctx, &f)? {
        return Err(CoreError::Denied(
            "only the uploader and people who read the books there can open this file".into(),
        ));
    }
    if !f.stored {
        return Err(CoreError::Invalid(
            "that file hasn't finished uploading".into(),
        ));
    }
    issue(conn, ctx, &f, Purpose::Download, random)
}

/// The files canister redeems a ticket the user handed it. Used once; refused
/// when expired, for another user or for the other purpose.
pub fn redeem(
    conn: &Connection,
    ctx: &Ctx,
    ticket: &[u8],
    user: &str,
    purpose: Purpose,
) -> CoreResult<Redeemed> {
    let bad = || CoreError::Denied("that ticket is not valid; ask for a new one".into());
    if ticket.len() != TICKET_BYTES {
        return Err(bad());
    }
    let found: Option<(i64, String, String, i64, Option<i64>)> = conn
        .query_row(
            "SELECT file_id, principal, purpose, expires_at_ns, used_at_ns FROM file_ticket
             WHERE hash = ?1",
            [digest(ticket)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((file_id, principal, p, expires, used)) = found else {
        return Err(bad());
    };
    if principal != user || p != purpose.key() || used.is_some() || (expires as u64) < ctx.now_ns {
        return Err(bad());
    }
    conn.execute(
        "UPDATE file_ticket SET used_at_ns = ?1 WHERE hash = ?2",
        rusqlite::params![ctx.now_ns as i64, digest(ticket)],
    )?;
    let f = get(conn, file_id)?;
    if purpose == Purpose::Upload && f.stored {
        return Err(CoreError::Invalid("that file is already stored".into()));
    }
    if !(purpose == Purpose::Download && is_picture(conn, f.id)?) {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok(match purpose {
                Purpose::Upload => "file.upload_start",
                Purpose::Download => "file.download",
            })
            .node(f.node_id)
            .record(&format!("file:{}", f.id))
            .after(user.as_bytes()),
        )?;
    }
    Ok(Redeemed {
        file_id: f.id,
        owner: f.owner,
        mime: f.mime,
        size: f.size,
        sha256: f.sha256,
    })
}

/// The files canister reports a file fully stored, its SHA-256 checked.
pub fn stored(conn: &Connection, ctx: &Ctx, file_id: i64, sha256: &[u8]) -> CoreResult<()> {
    let f = get(conn, file_id)?;
    if f.sha256 != sha256 {
        return Err(CoreError::Invalid("the SHA-256 doesn't match".into()));
    }
    if f.stored {
        return Ok(());
    }
    conn.execute(
        "UPDATE file SET status = 'stored', stored_at_ns = ?1 WHERE id = ?2",
        rusqlite::params![ctx.now_ns as i64, file_id],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("file.stored")
            .node(f.node_id)
            .record(&format!("file:{file_id}"))
            .after(&f.sha256),
    )
    .map(|_| ())
}

/// The caller's files, newest first (up to 200).
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<FileRecord>> {
    signed_in(ctx)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE owner_principal = ?1 ORDER BY id DESC LIMIT 200"
    ))?;
    let rows = stmt.query_map([&ctx.actor], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether a receipt already backs a drawer paid-out, a petty cash purchase or an
/// expense claim, so one photo can't cover two cash outflows (#199).
pub fn used_as_receipt(conn: &Connection, file_id: i64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM cash_paid_out WHERE receipt_file_id = ?1)
             OR EXISTS (SELECT 1 FROM petty_cash_entry WHERE receipt_file_id = ?1)
             OR EXISTS (SELECT 1 FROM claim WHERE file_id = ?1)",
        [file_id],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, ACCOUNTANT, MANAGER, OWNER, STAFF, STRANGER};

    const FILES: &str = "files-canister";
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    fn photo(node: i64, size: u64) -> UploadRequest {
        UploadRequest {
            node_id: node,
            kind: Kind::Receipt,
            name: "lunch.jpg".into(),
            mime: "image/jpeg".into(),
            size,
            sha256: Sha256::digest(size.to_le_bytes()).to_vec(),
        }
    }

    #[test]
    fn size_type_and_name_rules() {
        assert!(check(&photo(1, 200_000)).is_ok());
        // A 4 MB photo must be shrunk first.
        assert!(check(&photo(1, 4_000_000)).is_err());
        let pdf = UploadRequest {
            mime: "application/pdf".into(),
            name: "bill.pdf".into(),
            size: 4_000_000,
            ..photo(1, 1)
        };
        assert!(check(&pdf).is_ok());
        assert!(check(&UploadRequest {
            size: MAX_FILE_BYTES + 1,
            ..pdf.clone()
        })
        .is_err());
        assert!(check(&UploadRequest {
            mime: "text/html".into(),
            ..pdf.clone()
        })
        .is_err());
        assert!(check(&UploadRequest {
            name: "../x".into(),
            ..pdf.clone()
        })
        .is_err());
        assert!(check(&UploadRequest {
            sha256: vec![0; 31],
            ..pdf
        })
        .is_err());
    }

    #[test]
    fn storage_is_capped_per_person_and_for_the_business() {
        let s = sample();
        let fill = |who: &str, size: i64, status: &str, at_ns: u64| {
            s.conn
                .execute(
                    "INSERT INTO file (owner_principal, node_id, kind, name, mime, size, sha256,
                         status, created_at_ns)
                     VALUES (?1, ?2, 'receipt', 'x.pdf', 'application/pdf', ?3, zeroblob(32), ?4, ?5)",
                    rusqlite::params![who, s.location_1, size, status, at_ns as i64],
                )
                .unwrap();
        };
        let ask = |who: &str, n: u64| {
            request_upload(
                &s.conn,
                &at(who, NOW),
                &photo(s.location_1, n),
                [n as u8; 32],
            )
        };
        fill(STAFF, PERSON_QUOTA_BYTES - 100_000, "stored", 0);
        assert!(matches!(ask(STAFF, 200_000), Err(CoreError::Invalid(_))));
        assert!(ask(STAFF, 50_000).is_ok());
        // An upload abandoned more than a day ago no longer counts.
        fill(
            MANAGER,
            PERSON_QUOTA_BYTES,
            "pending",
            NOW - UNFINISHED_UPLOAD_NS - 1,
        );
        ask(MANAGER, 200_000).unwrap();
        for _ in 0..9 {
            fill(OWNER, PERSON_QUOTA_BYTES, "stored", 0);
        }
        assert!(matches!(ask(MANAGER, 200_001), Err(CoreError::Invalid(_))));
    }

    #[test]
    fn a_ticket_is_used_once_by_its_user_before_it_expires() {
        let s = sample();
        let t = request_upload(
            &s.conn,
            &at(STAFF, NOW),
            &photo(s.location_1, 200_000),
            [7; 32],
        )
        .unwrap();
        assert!(!t.already_stored);
        // Without a ticket, or someone else's, or the wrong purpose: refused.
        let files = at(FILES, NOW + 1);
        assert!(redeem(&s.conn, &files, &[0; 32], STAFF, Purpose::Upload).is_err());
        assert!(redeem(&s.conn, &files, &t.ticket, MANAGER, Purpose::Upload).is_err());
        assert!(redeem(&s.conn, &files, &t.ticket, STAFF, Purpose::Download).is_err());
        let r = redeem(&s.conn, &files, &t.ticket, STAFF, Purpose::Upload).unwrap();
        assert_eq!((r.file_id, r.size), (t.file_id, 200_000));
        assert!(redeem(&s.conn, &files, &t.ticket, STAFF, Purpose::Upload).is_err());
        // An expired ticket.
        let t2 = request_upload(
            &s.conn,
            &at(STAFF, NOW),
            &photo(s.location_1, 200_000),
            [8; 32],
        )
        .unwrap();
        assert_eq!(t2.file_id, t.file_id, "a half-done upload resumes");
        assert!(redeem(
            &s.conn,
            &at(FILES, NOW + TICKET_TTL_NS + 1),
            &t2.ticket,
            STAFF,
            Purpose::Upload
        )
        .is_err());
    }

    #[test]
    fn a_stored_duplicate_needs_no_upload() {
        let s = sample();
        let req = photo(s.location_1, 150_000);
        let t = request_upload(&s.conn, &at(STAFF, NOW), &req, [1; 32]).unwrap();
        assert!(stored(&s.conn, &at(FILES, NOW), t.file_id, &[0; 32]).is_err());
        stored(&s.conn, &at(FILES, NOW), t.file_id, &req.sha256).unwrap();
        let again = request_upload(&s.conn, &at(STAFF, NOW), &req, [2; 32]).unwrap();
        assert!(again.already_stored);
        assert_eq!(again.file_id, t.file_id);
        assert!(again.ticket.is_empty());
        assert_eq!(mine(&s.conn, &at(STAFF, NOW)).unwrap().len(), 1);
    }

    #[test]
    fn staff_cannot_download_another_persons_receipt() {
        let s = sample();
        let req = photo(s.location_1, 150_000);
        let t = request_upload(&s.conn, &at(MANAGER, NOW), &req, [1; 32]).unwrap();
        // Not stored yet: nobody downloads it.
        assert!(matches!(
            request_download(&s.conn, &at(MANAGER, NOW), t.file_id, [2; 32]),
            Err(CoreError::Invalid(_))
        ));
        stored(&s.conn, &at(FILES, NOW), t.file_id, &req.sha256).unwrap();
        assert!(matches!(
            request_download(&s.conn, &at(STAFF, NOW), t.file_id, [3; 32]),
            Err(CoreError::Denied(_))
        ));
        assert!(request_download(&s.conn, &at(STRANGER, NOW), t.file_id, [4; 32]).is_err());
        // The uploader and the accountant can.
        let d = request_download(&s.conn, &at(MANAGER, NOW), t.file_id, [5; 32]).unwrap();
        assert!(redeem(
            &s.conn,
            &at(FILES, NOW),
            &d.ticket,
            MANAGER,
            Purpose::Download
        )
        .is_ok());
        assert!(request_download(&s.conn, &at(ACCOUNTANT, NOW), t.file_id, [6; 32]).is_ok());
    }

    #[test]
    fn uploads_need_access_to_the_place_and_are_rate_limited() {
        let s = sample();
        assert!(matches!(
            request_upload(
                &s.conn,
                &at(STAFF, NOW),
                &photo(s.location_3, 1_000),
                [1; 32]
            ),
            Err(CoreError::Denied(_))
        ));
        for i in 0..MAX_UPLOADS_PER_HOUR as u64 {
            request_upload(
                &s.conn,
                &at(STAFF, NOW),
                &photo(s.location_1, 1_000 + i),
                [i as u8; 32],
            )
            .unwrap();
        }
        assert!(matches!(
            request_upload(
                &s.conn,
                &at(STAFF, NOW),
                &photo(s.location_1, 99_999),
                [200; 32]
            ),
            Err(CoreError::Invalid(_))
        ));
        assert!(request_upload(
            &s.conn,
            &at(STAFF, NOW + HOUR_NS + 1),
            &photo(s.location_1, 99_999),
            [201; 32]
        )
        .is_ok());
    }
}
