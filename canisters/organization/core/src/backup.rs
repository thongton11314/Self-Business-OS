//! Encrypted database export (#73; design doc "Admin portal" Backups; decisions
//! 0002 #6 and 0017 #3). An admin or the owner starts an export: the canister
//! copies the database to a snapshot file (one consistent copy) and encrypts it
//! to the owner's age public key, 1 MiB at a time as the browser downloads it,
//! so the plaintext never leaves the canister and only the owner can open the
//! file. Only the owner sets the key. A run lasts 24 hours at most; finishing or
//! starting another drops its key and snapshot.
//!
//! A canister controller can run the same export (decision 0029 #3, #227): the
//! owner's nightly script. Controllers can already download full snapshots, so
//! this adds no access; the file is the same, encrypted to the same key, and
//! audited the same way. The canister checks the caller is a controller.

use crate::access::cap;
use crate::{access, age, audit, ops, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Plaintext bytes per download chunk (16 age pieces); the sealed chunk stays
/// well under ICP's reply limit.
pub const CHUNK: u64 = 1024 * 1024;
pub const RUN_TTL_NS: u64 = 24 * 3600 * 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub recipient: String,
    pub at_ns: u64,
    /// Exports use the key from this time: 24 hours after a change (#194).
    pub active_from_ns: u64,
}

/// How long a changed export key waits before exports use it (#194).
pub const KEY_WAIT_NS: u64 = 24 * 3600 * 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: i64,
    pub by: String,
    pub by_name: Option<String>,
    pub started_at_ns: u64,
    pub plain_bytes: u64,
    /// Total size of the encrypted file.
    pub file_bytes: u64,
    pub chunks: u32,
    pub finished_at_ns: Option<u64>,
    /// Still downloadable.
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub recipient: Option<Recipient>,
    /// Newest first, up to 10.
    pub runs: Vec<Run>,
}

fn root(conn: &Connection) -> CoreResult<i64> {
    conn.query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("the organization isn't set up yet".into()))
}

/// Who is exporting: someone with an organization grant, or a canister
/// controller (checked by the canister before it calls in here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Grant,
    Controller,
}

fn may(conn: &Connection, ctx: &Ctx, by: By) -> CoreResult<i64> {
    match by {
        By::Grant => may_export(conn, ctx),
        By::Controller => root(conn),
    }
}

fn may_export(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    let top = root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, top)?;
    Ok(top)
}

pub fn recipient(conn: &Connection) -> CoreResult<Option<Recipient>> {
    Ok(conn
        .query_row(
            "SELECT recipient, at_ns, active_from_ns FROM export_key WHERE id = 1",
            [],
            |r| {
                Ok(Recipient {
                    recipient: r.get(0)?,
                    at_ns: r.get::<_, i64>(1)? as u64,
                    active_from_ns: r.get::<_, i64>(2)? as u64,
                })
            },
        )
        .optional()?)
}

/// Sets the age public key exports are encrypted to. The owner only: whoever
/// sets it can read every export. A change waits 24 hours before exports use it
/// and the owner is emailed, so a stolen owner session can't quietly point the
/// next export at its own key (#194); setting it again restarts the wait. The
/// first key ever set starts at once.
pub fn set_recipient(conn: &Connection, ctx: &Ctx, text: &str) -> CoreResult<()> {
    if !ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin sets the export key".into(),
        ));
    }
    age::parse_recipient(text)?;
    let first = recipient(conn)?.is_none();
    let from = if first {
        ctx.now_ns
    } else {
        ctx.now_ns + KEY_WAIT_NS
    };
    conn.execute(
        "INSERT INTO export_key (id, recipient, by_principal, at_ns, active_from_ns)
         VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET recipient = ?1, by_principal = ?2, at_ns = ?3,
             active_from_ns = ?4",
        rusqlite::params![text.trim(), &ctx.actor, ctx.now_ns as i64, from as i64],
    )?;
    crate::email::notify_owner(
        conn,
        ctx,
        "The export key was changed",
        &format!(
            "The key that encrypted database exports are locked to was {} by {}. {}If you \
             didn't do this, freeze the app (Admin, Operations) and set your own key again.",
            if first { "set" } else { "changed" },
            ctx.actor,
            if first {
                String::new()
            } else {
                "Exports wait 24 hours before they use it. ".to_string()
            }
        ),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ops.export_key")
            .node(root(conn)?)
            .after(text.trim().as_bytes()),
    )?;
    Ok(())
}

fn file_bytes(plain: u64, header: usize) -> u64 {
    header as u64 + age::sealed_len(plain)
}

fn row_to_run(r: &rusqlite::Row<'_>, now_ns: u64) -> rusqlite::Result<Run> {
    let started = r.get::<_, i64>(3)? as u64;
    let plain = r.get::<_, i64>(4)? as u64;
    let header: Vec<u8> = r.get(5)?;
    let has_key: bool = r.get(6)?;
    let finished: Option<i64> = r.get(7)?;
    Ok(Run {
        id: r.get(0)?,
        by: r.get(1)?,
        by_name: r.get(2)?,
        started_at_ns: started,
        plain_bytes: plain,
        file_bytes: file_bytes(plain, header.len()),
        chunks: plain.div_ceil(CHUNK).max(1) as u32,
        finished_at_ns: finished.map(|v| v as u64),
        open: has_key && finished.is_none() && now_ns < started + RUN_TTL_NS,
    })
}

const RUN_SELECT: &str = "SELECT e.id, e.by_principal, p.display_name, e.started_at_ns, e.plain_bytes, e.header,
        e.payload_key IS NOT NULL, e.finished_at_ns FROM export_run e LEFT JOIN person p ON p.principal = e.by_principal";

pub fn status(conn: &Connection, ctx: &Ctx) -> CoreResult<Status> {
    may_export(conn, ctx)?;
    let mut stmt = conn.prepare_cached(&format!("{RUN_SELECT} ORDER BY e.id DESC LIMIT 10"))?;
    let runs = stmt
        .query_map([], |r| row_to_run(r, ctx.now_ns))?
        .collect::<Result<_, _>>()?;
    Ok(Status {
        recipient: recipient(conn)?,
        runs,
    })
}

/// Checks the caller may export and a key is set; returns the key. Called
/// before the canister takes the snapshot.
pub fn check_start(conn: &Connection, ctx: &Ctx) -> CoreResult<[u8; 32]> {
    check_start_by(conn, ctx, By::Grant)
}

pub fn check_start_by(conn: &Connection, ctx: &Ctx, by: By) -> CoreResult<[u8; 32]> {
    may(conn, ctx, by)?;
    let r = recipient(conn)?.ok_or_else(|| {
        CoreError::Invalid(
            "the owner hasn't set the export key yet (Admin, Operations, Backups)".into(),
        )
    })?;
    if ctx.now_ns < r.active_from_ns {
        return Err(CoreError::Invalid(
            "the export key was just changed; exports use it 24 hours after the change".into(),
        ));
    }
    age::parse_recipient(&r.recipient)
}

/// Blanks every service key and token in an export snapshot attached as
/// `schema`, with secure delete so the old bytes don't stay in free pages
/// (#194). Keys are write-only (0003 #15): after a restore the owner pastes
/// them again.
pub fn scrub(conn: &Connection, schema: &str) -> CoreResult<()> {
    if !schema
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(CoreError::Invalid("schema name".into()));
    }
    conn.execute_batch(&format!(
        "PRAGMA {schema}.secure_delete = ON;
         UPDATE {schema}.integration SET secret = x'';
         UPDATE {schema}.plaid_item SET access_token = x'';
         UPDATE {schema}.export_run SET payload_key = NULL;"
    ))?;
    Ok(())
}

/// Seeds for one file from 32 random bytes.
pub fn seeds(random: &[u8; 32]) -> age::Seeds {
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(Some(b"business-os export"), random);
    let mut s = age::Seeds {
        file_key: [0; 16],
        ephemeral: [0; 32],
        nonce: [0; 16],
    };
    hk.expand(b"file key", &mut s.file_key).expect("16 bytes");
    hk.expand(b"ephemeral", &mut s.ephemeral).expect("32 bytes");
    hk.expand(b"nonce", &mut s.nonce).expect("16 bytes");
    s
}

/// Records a new run over a snapshot of `plain_bytes` bytes (taken by the
/// canister just before), closing any earlier one. Returns it.
pub fn start(conn: &Connection, ctx: &Ctx, random: &[u8; 32], plain_bytes: u64) -> CoreResult<Run> {
    start_by(conn, ctx, By::Grant, random, plain_bytes)
}

pub fn start_by(
    conn: &Connection,
    ctx: &Ctx,
    by: By,
    random: &[u8; 32],
    plain_bytes: u64,
) -> CoreResult<Run> {
    let top = may(conn, ctx, by)?;
    let to = check_start_by(conn, ctx, by)?;
    if plain_bytes == 0 {
        return Err(CoreError::Invalid("the snapshot is empty".into()));
    }
    conn.execute(
        "UPDATE export_run SET payload_key = NULL WHERE payload_key IS NOT NULL",
        [],
    )?;
    let (header, key) = age::header(&to, &seeds(random));
    conn.execute(
        "INSERT INTO export_run (by_principal, started_at_ns, plain_bytes, header, payload_key) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![&ctx.actor, ctx.now_ns as i64, plain_bytes as i64, header, key.to_vec()],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ops.export")
            .node(top)
            .record(&format!("export:{id}")),
    )?;
    get(conn, ctx, id)
}

fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Run> {
    conn.query_row(&format!("{RUN_SELECT} WHERE e.id = ?1"), [id], |r| {
        row_to_run(r, ctx.now_ns)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("export {id}")))
}

/// The file's header (age header and payload nonce): the first bytes to save.
pub fn header(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Vec<u8>> {
    header_by(conn, ctx, By::Grant, id)
}

pub fn header_by(conn: &Connection, ctx: &Ctx, by: By, id: i64) -> CoreResult<Vec<u8>> {
    may(conn, ctx, by)?;
    open_run(conn, ctx, id)?;
    Ok(
        conn.query_row("SELECT header FROM export_run WHERE id = ?1", [id], |r| {
            r.get(0)
        })?,
    )
}

fn open_run(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<(Run, [u8; 32])> {
    let run = get(conn, ctx, id)?;
    if !run.open {
        return Err(CoreError::Invalid(
            "this export has ended; start a new one".into(),
        ));
    }
    let key: Vec<u8> = conn.query_row(
        "SELECT payload_key FROM export_run WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?;
    Ok((
        run,
        key.try_into()
            .map_err(|_| CoreError::Db("bad export key".into()))?,
    ))
}

/// Encrypted chunk `index` of run `id`, read from the snapshot by `read(offset, len)`.
pub fn chunk(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    index: u32,
    read: impl FnOnce(u64, u64) -> CoreResult<Vec<u8>>,
) -> CoreResult<Vec<u8>> {
    chunk_by(conn, ctx, By::Grant, id, index, read)
}

pub fn chunk_by(
    conn: &Connection,
    ctx: &Ctx,
    by: By,
    id: i64,
    index: u32,
    read: impl FnOnce(u64, u64) -> CoreResult<Vec<u8>>,
) -> CoreResult<Vec<u8>> {
    may(conn, ctx, by)?;
    let (run, key) = open_run(conn, ctx, id)?;
    if index >= run.chunks {
        return Err(CoreError::Invalid(format!(
            "this export has {} chunks",
            run.chunks
        )));
    }
    let start = index as u64 * CHUNK;
    let len = CHUNK.min(run.plain_bytes - start);
    let plain = read(start, len)?;
    if plain.len() as u64 != len {
        return Err(CoreError::Invalid(
            "the snapshot changed; start a new export".into(),
        ));
    }
    Ok(age::seal_range(&key, start, run.plain_bytes, &plain))
}

/// Ends a run: its key is dropped (the canister deletes the snapshot).
pub fn finish(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    finish_by(conn, ctx, By::Grant, id)
}

pub fn finish_by(conn: &Connection, ctx: &Ctx, by: By, id: i64) -> CoreResult<()> {
    let top = may(conn, ctx, by)?;
    get(conn, ctx, id)?;
    conn.execute("UPDATE export_run SET payload_key = NULL, finished_at_ns = coalesce(finished_at_ns, ?2) WHERE id = ?1", rusqlite::params![id, ctx.now_ns as i64])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ops.export_done")
            .node(top)
            .record(&format!("export:{id}")),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, ADMIN, OWNER, STAFF};

    const KEY: &str = "age1ss5avwxdhe3rajl6xdx4kvut4fs26st8hs7v9vwhr8r0jwfs03uqgqgfh7";

    #[test]
    fn only_the_owner_sets_the_key() {
        let s = sample();
        // The owner or a Global Admin (0088); nobody else.
        assert!(matches!(
            set_recipient(&s.conn, &ctx(STAFF), KEY),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            set_recipient(&s.conn, &ctx(OWNER), "ssh-rsa AAA"),
            Err(CoreError::Invalid(_))
        ));
        set_recipient(&s.conn, &ctx(OWNER), KEY).unwrap();
        assert_eq!(
            status(&s.conn, &ctx(ADMIN))
                .unwrap()
                .recipient
                .unwrap()
                .recipient,
            KEY
        );
        assert!(status(&s.conn, &ctx(STAFF)).is_err());
    }

    #[test]
    fn a_changed_key_waits_24_hours() {
        let s = sample();
        set_recipient(&s.conn, &ctx(OWNER), KEY).unwrap();
        assert!(
            check_start(&s.conn, &ctx(ADMIN)).is_ok(),
            "the first key starts at once"
        );
        set_recipient(&s.conn, &ctx(OWNER), KEY).unwrap();
        assert!(matches!(
            check_start(&s.conn, &ctx(ADMIN)),
            Err(CoreError::Invalid(_))
        ));
        let later = Ctx {
            actor: ADMIN.into(),
            now_ns: crate::fixture::NOW + KEY_WAIT_NS,
        };
        assert!(check_start(&s.conn, &later).is_ok());
    }

    #[test]
    fn a_snapshot_keeps_no_service_keys() {
        let s = sample();
        let secret = b"sk-live-SECRET-TOKEN-1234567890";
        s.conn
            .execute(
                "INSERT INTO integration (service, secret, key_last4, status, active_from_ns,
                     connected_by, connected_at_ns)
                 VALUES ('square', ?1, '7890', 'ok', 0, 'x', 0)",
                [&secret[..]],
            )
            .unwrap();
        let path = std::env::temp_dir().join(format!("bos-scrub-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_str().unwrap();
        s.conn.execute("VACUUM INTO ?1", [p]).unwrap();
        s.conn.execute("ATTACH ?1 AS snap", [p]).unwrap();
        scrub(&s.conn, "snap").unwrap();
        s.conn.execute_batch("DETACH snap").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(
            !bytes.windows(secret.len()).any(|w| w == secret),
            "the key is still in the file"
        );
        assert!(scrub(&s.conn, "snap; DROP TABLE x").is_err());
    }

    #[test]
    fn an_export_downloads_in_chunks_and_ends() {
        let s = sample();
        assert!(
            matches!(
                check_start(&s.conn, &ctx(ADMIN)),
                Err(CoreError::Invalid(_))
            ),
            "no key yet"
        );
        set_recipient(&s.conn, &ctx(OWNER), KEY).unwrap();
        let total = 2 * CHUNK + 10;
        let data: Vec<u8> = (0..total).map(|i| (i % 7) as u8).collect();
        let run = start(&s.conn, &ctx(ADMIN), &[1; 32], total).unwrap();
        assert_eq!(run.chunks, 3);
        assert!(run.open);
        let h = header(&s.conn, &ctx(ADMIN), run.id).unwrap();
        let mut size = h.len() as u64;
        for i in 0..run.chunks {
            let c = chunk(&s.conn, &ctx(ADMIN), run.id, i, |o, l| {
                Ok(data[o as usize..(o + l) as usize].to_vec())
            })
            .unwrap();
            size += c.len() as u64;
        }
        assert_eq!(size, run.file_bytes);
        assert!(chunk(&s.conn, &ctx(ADMIN), run.id, 3, |_, _| Ok(vec![])).is_err());
        assert!(chunk(&s.conn, &ctx(STAFF), run.id, 0, |_, _| Ok(vec![])).is_err());
        // Same chunk twice gives the same bytes, so a download can resume.
        let a = chunk(&s.conn, &ctx(OWNER), run.id, 1, |o, l| {
            Ok(data[o as usize..(o + l) as usize].to_vec())
        })
        .unwrap();
        let b = chunk(&s.conn, &ctx(OWNER), run.id, 1, |o, l| {
            Ok(data[o as usize..(o + l) as usize].to_vec())
        })
        .unwrap();
        assert_eq!(a, b);
        finish(&s.conn, &ctx(ADMIN), run.id).unwrap();
        assert!(chunk(&s.conn, &ctx(ADMIN), run.id, 0, |_, _| Ok(vec![
            0;
            CHUNK
                as usize
        ]))
        .is_err());
        let st = status(&s.conn, &ctx(OWNER)).unwrap();
        assert!(!st.runs[0].open && st.runs[0].finished_at_ns.is_some());
        // A new run closes the old one.
        let r1 = start(&s.conn, &ctx(ADMIN), &[2; 32], 10).unwrap();
        let r2 = start(&s.conn, &ctx(ADMIN), &[3; 32], 10).unwrap();
        assert!(header(&s.conn, &ctx(ADMIN), r1.id).is_err());
        assert!(header(&s.conn, &ctx(ADMIN), r2.id).is_ok());
        // The payload key is never in the audit trail, and the run expires.
        let late = Ctx {
            actor: ADMIN.into(),
            now_ns: crate::fixture::NOW + RUN_TTL_NS,
        };
        assert!(header(&s.conn, &late, r2.id).is_err());
    }

    #[test]
    fn a_controller_exports_without_a_grant_and_is_audited() {
        let s = sample();
        let ctl = "controller-principal-nightly";
        assert!(
            matches!(
                check_start_by(&s.conn, &ctx(ctl), By::Controller),
                Err(CoreError::Invalid(_))
            ),
            "no key yet: the script says so"
        );
        set_recipient(&s.conn, &ctx(OWNER), KEY).unwrap();
        // Without a grant the app path refuses the same principal.
        assert!(check_start(&s.conn, &ctx(ctl)).is_err());
        let before = crate::audit::count(&s.conn).unwrap();
        let data: Vec<u8> = (0..(CHUNK + 5)).map(|i| (i % 11) as u8).collect();
        let run = start_by(
            &s.conn,
            &ctx(ctl),
            By::Controller,
            &[9; 32],
            data.len() as u64,
        )
        .unwrap();
        assert_eq!(run.by, ctl);
        assert_eq!(run.chunks, 2);
        let mut file = header_by(&s.conn, &ctx(ctl), By::Controller, run.id).unwrap();
        for i in 0..run.chunks {
            file.extend(
                chunk_by(&s.conn, &ctx(ctl), By::Controller, run.id, i, |o, l| {
                    Ok(data[o as usize..(o + l) as usize].to_vec())
                })
                .unwrap(),
            );
        }
        assert_eq!(file.len() as u64, run.file_bytes);
        // Same file as the app's export: an age file to the owner's key.
        assert!(file.starts_with(b"age-encryption.org/v1"));
        assert!(!file.windows(data.len().min(64)).any(|w| w == &data[..64]));
        finish_by(&s.conn, &ctx(ctl), By::Controller, run.id).unwrap();
        assert_eq!(
            crate::audit::count(&s.conn).unwrap(),
            before + 2,
            "ops.export and ops.export_done"
        );
        let st = status(&s.conn, &ctx(OWNER)).unwrap();
        assert_eq!(st.runs[0].by, ctl);
        assert!(!st.runs[0].open);
    }
}
