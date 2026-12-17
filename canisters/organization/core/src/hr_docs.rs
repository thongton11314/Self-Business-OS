//! Onboarding documents signed on the phone (#588, decision 0075, board 95).
//!
//! A company keeps documents for people to sign (policies, the handbook), an
//! offer letter filled from the approved hire, and uploads (photo ID, work
//! permit) for HR to review. Each document is for some job titles, or every
//! title when it names none. HR and the owner (`people.manage` at the company)
//! write and publish them; every published version is kept as it was, with
//! its SHA-256.
//!
//! A person reads a document and signs by ticking "I agree" and typing their
//! name. A new hire can do it from the invite before day one (the `NewHire`
//! access kind lets the sign call through for their own documents only). The
//! signature keeps the typed name, the time, the version and the SHA-256 of the
//! exact text signed, so the signed copy (a PDF made from that text) can be
//! shown again and checked. A new version gives everyone already on the
//! document a task to sign it; older signatures stay.
//!
//! Managers (`people.read` at the person's place) see only whether each
//! document is signed or reviewed, never its text, the offer letter or the
//! files. The person, HR and the owner open the signed copy; every opening is
//! audited.
//!
//! Pay rates stay sealed (decision 0034), so the offer letter is filled with
//! the name, company, place, job title, start date, pay type and manager, not
//! an amount.

use crate::access::{self, cap};
use crate::hiring::access_principals;
use crate::{audit, localtime, org, package, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

const MAX_NAME: usize = 80;
const MAX_TYPED_NAME: usize = 120;
/// About 60 printed pages: a long handbook fits, a dump doesn't.
pub const MAX_BODY_CHARS: usize = 200_000;
/// What the offer letter fills in.
pub const OFFER_FIELDS: [&str; 7] = [
    "{name}",
    "{company}",
    "{place}",
    "{title}",
    "{start_date}",
    "{pay_type}",
    "{manager}",
];
const PDF_WIDTH: usize = 95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sign,
    Offer,
    Upload,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Sign => "sign",
            Kind::Offer => "offer",
            Kind::Upload => "upload",
        }
    }
    fn from_key(k: &str) -> Kind {
        match k {
            "offer" => Kind::Offer,
            "upload" => Kind::Upload,
            _ => Kind::Sign,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocInput {
    pub id: Option<i64>,
    pub company_id: i64,
    pub name: String,
    pub kind: Kind,
    pub archived: bool,
    /// Job titles it is for; empty means every title.
    pub title_ids: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: i64,
    pub version: i64,
    pub body: String,
    pub sha256: String,
    pub published_at_ns: u64,
}

/// A document as HR sees it, with its latest version and how many of the
/// people it is for have signed (or had an upload reviewed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: i64,
    pub company_id: i64,
    pub name: String,
    pub kind: Kind,
    pub archived: bool,
    pub title_ids: Vec<i64>,
    pub latest: Option<Version>,
    pub people: u32,
    pub done: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not signed, or nothing uploaded yet.
    ToDo,
    /// Signed the latest version.
    Signed,
    /// Signed an older version; the latest waits.
    NewVersion,
    /// Uploaded; HR hasn't reviewed it.
    WithHr,
    Reviewed,
}

/// One document for one person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonDoc {
    pub doc_id: i64,
    pub name: String,
    pub kind: Kind,
    pub state: State,
    /// The version to sign now (the latest).
    pub version_id: Option<i64>,
    pub version: Option<i64>,
    /// Their latest signature, or their latest upload.
    pub signed_version: Option<i64>,
    pub done_at_ns: Option<u64>,
    /// The signed copy, the upload and the text: only for the person, HR and
    /// the owner. Managers see the state alone.
    pub signature_id: Option<i64>,
    pub upload_id: Option<i64>,
    pub file_id: Option<i64>,
    /// The text to read before signing (the filled offer letter); only in the
    /// person's own list.
    pub body: Option<String>,
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    Ok(())
}

fn can(conn: &Connection, ctx: &Ctx, c: access::Cap, place: i64) -> bool {
    access::authorize(conn, ctx, c, place).is_ok()
}

fn is_me(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    Ok(access_principals(conn, person)?.contains(&ctx.actor))
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn get_doc(conn: &Connection, id: i64) -> CoreResult<(i64, String, Kind, bool)> {
    conn.query_row(
        "SELECT company_id, name, kind, archived FROM hr_doc WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                Kind::from_key(&r.get::<_, String>(2)?),
                r.get::<_, i64>(3)? != 0,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("document {id}")))
}

fn titles_of(conn: &Connection, doc: i64) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached("SELECT job_title_id FROM hr_doc_title WHERE doc_id = ?1 ORDER BY 1")?
        .query_map([doc], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn latest(conn: &Connection, doc: i64) -> CoreResult<Option<Version>> {
    Ok(conn
        .query_row(
            "SELECT id, version, body, sha256, published_at_ns FROM hr_doc_version
             WHERE doc_id = ?1 ORDER BY version DESC LIMIT 1",
            [doc],
            |r| {
                Ok(Version {
                    id: r.get(0)?,
                    version: r.get(1)?,
                    body: r.get(2)?,
                    sha256: r.get(3)?,
                    published_at_ns: r.get::<_, i64>(4)? as u64,
                })
            },
        )
        .optional()?)
}

/// Adds or changes a document: its name, kind, titles or archived flag
/// (people.manage at the company). The kind can't change once a version is
/// published.
pub fn save_doc(conn: &Connection, ctx: &Ctx, input: &DocInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, input.company_id)?;
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.contains(['\r', '\n']) {
        return Err(invalid(format!(
            "the document's name: one line of up to {MAX_NAME} characters"
        )));
    }
    for t in &input.title_ids {
        let ok: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM job_title WHERE id = ?1)",
            [t],
            |r| r.get(0),
        )?;
        if !ok {
            return Err(invalid(format!("no job title {t}")));
        }
    }
    let taken: Option<i64> = conn
        .query_row(
            "SELECT id FROM hr_doc WHERE company_id = ?1 AND name = ?2",
            (input.company_id, name),
            |r| r.get(0),
        )
        .optional()?;
    if taken.is_some() && taken != input.id {
        return Err(invalid("a document with that name already exists"));
    }
    let id = match input.id {
        Some(id) => {
            let (company, _, kind, _) = get_doc(conn, id)?;
            if company != input.company_id {
                return Err(invalid("a document stays with its company"));
            }
            if kind != input.kind && latest(conn, id)?.is_some() {
                return Err(invalid(
                    "a published document keeps its kind; add a new one instead",
                ));
            }
            conn.execute(
                "UPDATE hr_doc SET name = ?2, kind = ?3, archived = ?4, updated_by = ?5,
                     updated_at_ns = ?6 WHERE id = ?1",
                rusqlite::params![
                    id,
                    name,
                    input.kind.key(),
                    input.archived as i64,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.execute("DELETE FROM hr_doc_title WHERE doc_id = ?1", [id])?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO hr_doc (company_id, name, kind, archived, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    input.company_id,
                    name,
                    input.kind.key(),
                    input.archived as i64,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    for t in &input.title_ids {
        conn.execute(
            "INSERT OR IGNORE INTO hr_doc_title (doc_id, job_title_id) VALUES (?1, ?2)",
            (id, t),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.save")
            .node(input.company_id)
            .record(&format!("hr_doc:{id}")),
    )?;
    Ok(id)
}

/// Publishes a new version of a document's text (people.manage). Everyone who
/// signed an earlier version gets a task to sign this one; their older
/// signatures stay. Returns the version's id.
pub fn publish(conn: &Connection, ctx: &Ctx, doc: i64, body: &str) -> CoreResult<i64> {
    signed_in(ctx)?;
    let (company, name, kind, archived) = get_doc(conn, doc)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    if archived {
        return Err(invalid("bring the document back before publishing it"));
    }
    let body = body.trim_end().replace("\r\n", "\n");
    if body.trim().is_empty() && kind != Kind::Upload {
        return Err(invalid("write the document's text first"));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(invalid(format!(
            "a document holds up to {MAX_BODY_CHARS} characters; split it in two"
        )));
    }
    let prev = latest(conn, doc)?;
    if prev.as_ref().is_some_and(|v| v.body == body) {
        return Err(invalid("nothing changed since the last version"));
    }
    let version = prev.as_ref().map_or(1, |v| v.version + 1);
    let hash = sha256_hex(&body);
    conn.execute(
        "INSERT INTO hr_doc_version (doc_id, version, body, sha256, published_by, published_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![doc, version, body, hash, ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    // Everyone still on the document who signed an older version.
    if prev.is_some() && kind != Kind::Upload {
        let today = localtime::local_date(ctx.now_ns, &org::get(conn, company)?.time_zone);
        let signers: Vec<i64> = conn
            .prepare(
                "SELECT DISTINCT s.person_id FROM hr_doc_signature s
                 JOIN hr_doc_version v ON v.id = s.version_id WHERE v.doc_id = ?1",
            )?
            .query_map([doc], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let title = format!("Sign the new version of {name}");
        for person in signers {
            if !required_for(conn, doc, person, &today)? {
                continue;
            }
            for p in access_principals(conn, person)? {
                tasks::assign(
                    conn,
                    ctx,
                    &p,
                    &title,
                    &format!("hr_doc:{doc}"),
                    Some(company),
                    None,
                )?;
            }
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.publish")
            .node(company)
            .record(&format!("hr_doc:{doc}"))
            .after(format!("version {version} {hash}").as_bytes()),
    )?;
    Ok(id)
}

/// The jobs a person has at a company that haven't ended: (title, place).
fn jobs_at(
    conn: &Connection,
    person: i64,
    company: i64,
    today: &str,
) -> CoreResult<Vec<(Option<i64>, i64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT job_title_id, COALESCE(location_id, company_id) FROM job
             WHERE person_id = ?1 AND company_id = ?2 AND (end_date IS NULL OR end_date >= ?3)",
        )?
        .query_map(rusqlite::params![person, company, today], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?)
}

/// The latest approved hire at the company, for the offer letter.
fn approved_hire(conn: &Connection, person: i64, company: i64) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM hire_request WHERE person_id = ?1 AND company_id = ?2
               AND status = 'approved' ORDER BY id DESC LIMIT 1",
            (person, company),
            |r| r.get(0),
        )
        .optional()?)
}

/// Is the document for this person: a job at its company that hasn't ended,
/// with one of its titles (or it names none)? An offer letter is only for
/// someone hired through the app.
fn required_for(conn: &Connection, doc: i64, person: i64, today: &str) -> CoreResult<bool> {
    let (company, _, kind, archived) = get_doc(conn, doc)?;
    if archived {
        return Ok(false);
    }
    let jobs = jobs_at(conn, person, company, today)?;
    if jobs.is_empty() {
        return Ok(false);
    }
    if kind == Kind::Offer && approved_hire(conn, person, company)?.is_none() {
        return Ok(false);
    }
    let titles = titles_of(conn, doc)?;
    Ok(titles.is_empty()
        || jobs
            .iter()
            .any(|(t, _)| t.is_some_and(|t| titles.contains(&t))))
}

/// The documents a person is asked for, at every company they work for.
fn docs_for(conn: &Connection, person: i64, now_ns: u64) -> CoreResult<Vec<(i64, i64)>> {
    let companies: Vec<i64> = conn
        .prepare_cached("SELECT DISTINCT company_id FROM job WHERE person_id = ?1")?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for company in companies {
        let today = localtime::local_date(now_ns, &org::get(conn, company)?.time_zone);
        let docs: Vec<i64> = conn
            .prepare_cached(
                "SELECT id FROM hr_doc WHERE company_id = ?1 AND archived = 0 ORDER BY name, id",
            )?
            .query_map([company], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for d in docs {
            if required_for(conn, d, person, &today)? {
                out.push((d, company));
            }
        }
    }
    Ok(out)
}

/// The offer letter filled in for this person.
fn fill_offer(conn: &Connection, body: &str, person: i64, company: i64) -> CoreResult<String> {
    let Some(hire) = approved_hire(conn, person, company)? else {
        return Err(invalid("no approved hire to fill the offer letter from"));
    };
    let (name, place, title, start, pay_type, job, requested_by): (
        String,
        i64,
        Option<i64>,
        String,
        String,
        Option<i64>,
        String,
    ) = conn.query_row(
        "SELECT p.display_name, COALESCE(h.location_id, h.company_id), h.job_title_id,
                h.start_date, h.pay_type, h.job_id, h.requested_by
         FROM hire_request h JOIN person p ON p.id = h.person_id WHERE h.id = ?1",
        [hire],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        },
    )?;
    let title: String = match title {
        Some(t) => conn
            .query_row("SELECT name FROM job_title WHERE id = ?1", [t], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_default(),
        None => String::new(),
    };
    let manager: Option<String> = match job {
        Some(j) => conn
            .query_row(
                "SELECT m.display_name FROM job j JOIN person m ON m.id = j.manager_id WHERE j.id = ?1",
                [j],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    let manager = match manager {
        Some(m) => m,
        None => crate::handover::name_of(conn, &requested_by)?,
    };
    let pay_type = if pay_type == "salary" {
        "salaried"
    } else {
        "hourly"
    };
    Ok(body
        .replace("{name}", &name)
        .replace("{company}", &org::get(conn, company)?.name)
        .replace("{place}", &org::get(conn, place)?.name)
        .replace("{title}", &title)
        .replace("{start_date}", &start)
        .replace("{pay_type}", pay_type)
        .replace("{manager}", &manager))
}

fn person_docs(
    conn: &Connection,
    person: i64,
    now_ns: u64,
    full: bool,
    with_body: bool,
) -> CoreResult<Vec<PersonDoc>> {
    let mut out = Vec::new();
    for (doc, company) in docs_for(conn, person, now_ns)? {
        let (_, name, kind, _) = get_doc(conn, doc)?;
        let v = latest(conn, doc)?;
        let mut d = PersonDoc {
            doc_id: doc,
            name,
            kind,
            state: State::ToDo,
            version_id: v.as_ref().map(|v| v.id),
            version: v.as_ref().map(|v| v.version),
            signed_version: None,
            done_at_ns: None,
            signature_id: None,
            upload_id: None,
            file_id: None,
            body: None,
        };
        if kind == Kind::Upload {
            let up: Option<(i64, i64, i64, Option<i64>)> = conn
                .query_row(
                    "SELECT id, file_id, uploaded_at_ns, reviewed_at_ns FROM hr_doc_upload
                     WHERE doc_id = ?1 AND person_id = ?2 ORDER BY id DESC LIMIT 1",
                    (doc, person),
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((id, file, at, reviewed)) = up {
                d.state = if reviewed.is_some() {
                    State::Reviewed
                } else {
                    State::WithHr
                };
                d.done_at_ns = Some(reviewed.unwrap_or(at) as u64);
                if full {
                    d.upload_id = Some(id);
                    d.file_id = Some(file);
                }
            }
            if with_body {
                d.body = v.map(|v| v.body);
            }
        } else {
            let Some(v) = v else { continue };
            let s: Option<(i64, i64, i64)> = conn
                .query_row(
                    "SELECT s.id, ver.version, s.signed_at_ns FROM hr_doc_signature s
                     JOIN hr_doc_version ver ON ver.id = s.version_id
                     WHERE ver.doc_id = ?1 AND s.person_id = ?2
                     ORDER BY ver.version DESC LIMIT 1",
                    (doc, person),
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((id, ver, at)) = s {
                d.state = if ver >= v.version {
                    State::Signed
                } else {
                    State::NewVersion
                };
                d.signed_version = Some(ver);
                d.done_at_ns = Some(at as u64);
                if full {
                    d.signature_id = Some(id);
                }
            }
            if with_body {
                d.body = Some(if kind == Kind::Offer {
                    fill_offer(conn, &v.body, person, company)?
                } else {
                    v.body
                });
            }
        }
        out.push(d);
    }
    Ok(out)
}

fn place_of_person(conn: &Connection, person: i64) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT DISTINCT COALESCE(location_id, company_id) FROM job WHERE person_id = ?1",
        )?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// May the caller manage this person's documents: HR or the owner
/// (people.manage) at one of the companies they work for?
fn manages(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    let companies: Vec<i64> = conn
        .prepare_cached("SELECT DISTINCT company_id FROM job WHERE person_id = ?1")?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(companies
        .iter()
        .any(|c| can(conn, ctx, cap::PEOPLE_MANAGE, *c)))
}

/// A company's documents with their latest version and counts
/// (people.manage).
pub fn docs(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Vec<Doc>> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM hr_doc WHERE company_id = ?1 ORDER BY archived, name, id")?
        .query_map([company], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let people: Vec<i64> = conn
        .prepare("SELECT DISTINCT person_id FROM job WHERE company_id = ?1")?
        .query_map([company], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let today = localtime::local_date(ctx.now_ns, &org::get(conn, company)?.time_zone);
    let mut out = Vec::new();
    for id in ids {
        let (_, name, kind, archived) = get_doc(conn, id)?;
        let latest = latest(conn, id)?;
        let (mut n, mut done) = (0, 0);
        for p in &people {
            if !required_for(conn, id, *p, &today)? {
                continue;
            }
            n += 1;
            let ok: bool = match (kind, &latest) {
                (Kind::Upload, _) => conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM hr_doc_upload WHERE doc_id = ?1 AND person_id = ?2
                       AND reviewed_at_ns IS NOT NULL)",
                    (id, p),
                    |r| r.get(0),
                )?,
                (_, Some(v)) => conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM hr_doc_signature WHERE version_id = ?1 AND person_id = ?2)",
                    (v.id, p),
                    |r| r.get(0),
                )?,
                (_, None) => false,
            };
            done += ok as u32;
        }
        out.push(Doc {
            id,
            company_id: company,
            name,
            kind,
            archived,
            title_ids: titles_of(conn, id)?,
            latest,
            people: n,
            done,
        });
    }
    Ok(out)
}

/// A person's documents: signed or not, for HR, the owner, their managers
/// (people.read at their place) and themselves. Only the person, HR and the
/// owner get the signed copy and the upload; managers see the state alone.
pub fn of_person(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<Vec<PersonDoc>> {
    signed_in(ctx)?;
    let me = is_me(conn, ctx, person)?;
    let full = me || manages(conn, ctx, person)?;
    if !full
        && !place_of_person(conn, person)?
            .iter()
            .any(|p| can(conn, ctx, cap::PEOPLE_READ, *p))
    {
        return Err(CoreError::Denied(
            "you can't see this person's documents".into(),
        ));
    }
    person_docs(conn, person, ctx.now_ns, full, false)
}

fn my_person(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

/// The caller's own documents with the text to read (the offer letter filled
/// in). A new hire calls it before day one.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<PersonDoc>> {
    signed_in(ctx)?;
    match my_person(conn, ctx)? {
        Some(p) => person_docs(conn, p, ctx.now_ns, true, true),
        None => Ok(Vec::new()),
    }
}

/// Signs a version of one of the caller's own documents: "I agree" and the
/// typed name. The version is the one the caller read, so a document changed
/// while a new hire was reading is signed as they saw it; the newer version
/// then waits as its own row. Returns the signature's id.
pub fn sign(conn: &Connection, ctx: &Ctx, version: i64, typed_name: &str) -> CoreResult<i64> {
    sign_version(conn, ctx, version, typed_name, true)
}

/// Signs a version. `asked` checks the document is one the person is asked to
/// sign by job title; a training Sign step passes false, since the program's
/// audience asks them instead (#645).
fn sign_version(
    conn: &Connection,
    ctx: &Ctx,
    version: i64,
    typed_name: &str,
    asked: bool,
) -> CoreResult<i64> {
    signed_in(ctx)?;
    let typed = typed_name.trim();
    if typed.is_empty() || typed.chars().count() > MAX_TYPED_NAME || typed.contains(['\r', '\n']) {
        return Err(invalid("type your full name to sign"));
    }
    let person = my_person(conn, ctx)?
        .ok_or_else(|| CoreError::Denied("only the person can sign their documents".into()))?;
    let (doc, body): (i64, String) = conn
        .query_row(
            "SELECT doc_id, body FROM hr_doc_version WHERE id = ?1",
            [version],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("document version {version}")))?;
    let (company, name, kind, _) = get_doc(conn, doc)?;
    let today = localtime::local_date(ctx.now_ns, &org::get(conn, company)?.time_zone);
    if kind == Kind::Upload {
        return Err(invalid("this document is uploaded, not signed"));
    }
    if asked && !required_for(conn, doc, person, &today)? {
        return Err(CoreError::Denied(
            "this document isn't one you're asked to sign".into(),
        ));
    }
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM hr_doc_signature WHERE person_id = ?1 AND version_id = ?2)",
        (person, version),
        |r| r.get(0),
    )?;
    if done {
        return Err(invalid("you already signed this version"));
    }
    let (text, kept) = if kind == Kind::Offer {
        let t = fill_offer(conn, &body, person, company)?;
        (t.clone(), Some(t))
    } else {
        (body, None)
    };
    let hash = sha256_hex(&text);
    conn.execute(
        "INSERT INTO hr_doc_signature (person_id, version_id, typed_name, signed_text, sha256,
             signed_by, signed_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            person,
            version,
            typed,
            kept,
            hash,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    // A task to sign the new version is done once it's signed.
    conn.execute(
        "UPDATE task SET done_at_ns = ?3 WHERE record = ?1 AND assignee = ?2 AND done_at_ns IS NULL",
        rusqlite::params![format!("hr_doc:{doc}"), ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.sign")
            .node(company)
            .record(&format!("hr_doc_signature:{id}"))
            .after(format!("{name} {hash}").as_bytes()),
    )?;
    Ok(id)
}

// --- Training Sign steps (#645) ---------------------------------------------

/// The document a training Sign step asks for, as the person sees it: the
/// latest version's text and their newest signature of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepDoc {
    pub doc_id: i64,
    pub name: String,
    pub version: u32,
    pub body: String,
    pub sha256: String,
    /// They signed the latest version already.
    pub signed_latest: bool,
    /// Their newest signature of any version: (signature id, signed at).
    pub signature: Option<(i64, u64)>,
}

/// Checks a document can be a training Sign step: a published "sign"
/// document, not archived, at a company where the caller is HR or the owner.
/// Returns its name.
pub(crate) fn check_step_doc(conn: &Connection, ctx: &Ctx, doc: i64) -> CoreResult<String> {
    let (company, name, kind, archived) = get_doc(conn, doc)?;
    if !can(conn, ctx, cap::PEOPLE_MANAGE, company) {
        return Err(CoreError::Denied(
            "only HR and the owner pick onboarding documents".into(),
        ));
    }
    if kind != Kind::Sign {
        return Err(invalid(format!("{name} isn't a document to sign")));
    }
    if archived {
        return Err(invalid(format!("{name} is archived")));
    }
    if latest(conn, doc)?.is_none() {
        return Err(invalid(format!("publish {name} first")));
    }
    Ok(name)
}

/// What a training Sign step shows `person`.
pub(crate) fn step_doc(conn: &Connection, doc: i64, person: i64) -> CoreResult<Option<StepDoc>> {
    let Some(v) = latest(conn, doc)? else {
        return Ok(None);
    };
    let (_, name, _, _) = get_doc(conn, doc)?;
    let signature: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT s.id, s.signed_at_ns, s.version_id FROM hr_doc_signature s
             JOIN hr_doc_version v ON v.id = s.version_id
             WHERE v.doc_id = ?1 AND s.person_id = ?2
             ORDER BY v.version DESC, s.signed_at_ns DESC LIMIT 1",
            (doc, person),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(Some(StepDoc {
        doc_id: doc,
        name,
        version: v.version as u32,
        body: v.body,
        sha256: v.sha256,
        signed_latest: signature.is_some_and(|s| s.2 == v.id),
        signature: signature.map(|s| (s.0, s.1 as u64)),
    }))
}

/// Signs the latest version of a training step's document for the caller,
/// unless they signed it already. Returns the signature's id.
pub(crate) fn sign_for_step(
    conn: &Connection,
    ctx: &Ctx,
    doc: i64,
    typed_name: &str,
) -> CoreResult<i64> {
    let person = my_person(conn, ctx)?
        .ok_or_else(|| CoreError::Denied("only the person can sign their documents".into()))?;
    let d = step_doc(conn, doc, person)?
        .ok_or_else(|| invalid("this document has no published version"))?;
    if d.signed_latest {
        if let Some((id, _)) = d.signature {
            return Ok(id);
        }
    }
    let v = latest(conn, doc)?.ok_or_else(|| invalid("this document has no published version"))?;
    sign_version(conn, ctx, v.id, typed_name, false)
}

/// Adds an upload (a photo ID, a work permit) for HR to review: by the person
/// once their access has started, or by HR or the owner for them. The file
/// must already be stored and uploaded by the caller.
pub fn add_upload(
    conn: &Connection,
    ctx: &Ctx,
    doc: i64,
    person: i64,
    file: i64,
) -> CoreResult<i64> {
    signed_in(ctx)?;
    let (company, name, kind, _) = get_doc(conn, doc)?;
    if kind != Kind::Upload {
        return Err(invalid("this document is signed, not uploaded"));
    }
    if !is_me(conn, ctx, person)? {
        access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    }
    let today = localtime::local_date(ctx.now_ns, &org::get(conn, company)?.time_zone);
    if !required_for(conn, doc, person, &today)? {
        return Err(invalid("this document isn't asked of them"));
    }
    let f = crate::files::get(conn, file)?;
    if !f.stored || f.owner != ctx.actor {
        return Err(invalid("upload the file first"));
    }
    conn.execute(
        "INSERT INTO hr_doc_upload (doc_id, person_id, file_id, uploaded_by, uploaded_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![doc, person, file, ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.upload")
            .node(company)
            .record(&format!("hr_doc_upload:{id}"))
            .after(name.as_bytes()),
    )?;
    Ok(id)
}

/// HR or the owner marks an upload reviewed; only then does it count. Nobody
/// reviews their own.
pub fn review(conn: &Connection, ctx: &Ctx, upload: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let (doc, person, reviewed): (i64, i64, Option<i64>) = conn
        .query_row(
            "SELECT doc_id, person_id, reviewed_at_ns FROM hr_doc_upload WHERE id = ?1",
            [upload],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("upload {upload}")))?;
    let (company, _, _, _) = get_doc(conn, doc)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    if is_me(conn, ctx, person)? {
        return Err(CoreError::Denied(
            "someone else reviews your own documents".into(),
        ));
    }
    if reviewed.is_some() {
        return Ok(());
    }
    conn.execute(
        "UPDATE hr_doc_upload SET reviewed_by = ?2, reviewed_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![upload, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.review")
            .node(company)
            .record(&format!("hr_doc_upload:{upload}")),
    )?;
    Ok(())
}

/// For the files canister's download rule: HR or the owner may open a file
/// uploaded as someone's document. None when the file isn't one.
pub fn may_read_upload(conn: &Connection, ctx: &Ctx, file: i64) -> CoreResult<Option<bool>> {
    let rows: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT d.company_id, u.person_id FROM hr_doc_upload u JOIN hr_doc d ON d.id = u.doc_id
             WHERE u.file_id = ?1",
        )?
        .query_map([file], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    for (company, person) in rows {
        if can(conn, ctx, cap::PEOPLE_MANAGE, company) || is_me(conn, ctx, person)? {
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.lines() {
        let para = para.trim_end();
        if para.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    out
}

/// The signed copy as a PDF: the text as signed, then the typed name, the
/// time, the version and the SHA-256. The person, HR and the owner open it;
/// the text is checked against the fingerprint first. Audited.
pub fn signed_pdf(conn: &Connection, ctx: &Ctx, signature: i64) -> CoreResult<Vec<u8>> {
    signed_in(ctx)?;
    type Row = (
        i64,
        String,
        Option<String>,
        String,
        i64,
        String,
        i64,
        i64,
        String,
    );
    let (person, typed, kept, hash, at, body, version, doc, person_name): Row = conn
        .query_row(
            "SELECT s.person_id, s.typed_name, s.signed_text, s.sha256, s.signed_at_ns, v.body,
                    v.version, v.doc_id, p.display_name
             FROM hr_doc_signature s JOIN hr_doc_version v ON v.id = s.version_id
             JOIN person p ON p.id = s.person_id WHERE s.id = ?1",
            [signature],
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
                ))
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("signature {signature}")))?;
    let (company, name, _, _) = get_doc(conn, doc)?;
    if !is_me(conn, ctx, person)? && !can(conn, ctx, cap::PEOPLE_MANAGE, company) {
        return Err(CoreError::Denied(
            "only the person, HR and the owner open signed documents".into(),
        ));
    }
    let text = kept.unwrap_or(body);
    if sha256_hex(&text) != hash {
        return Err(CoreError::Invalid(
            "the stored text no longer matches its fingerprint; tell the owner".into(),
        ));
    }
    let tz = org::get(conn, company)?.time_zone;
    let when = format!(
        "{} {} ({tz})",
        localtime::local_date(at as u64, &tz),
        localtime::local_time_hm(at as u64, &tz)
    );
    let mut lines = vec![format!("{name}, version {version}"), String::new()];
    lines.extend(wrap(&text, PDF_WIDTH));
    lines.push(String::new());
    lines.push(format!(
        "Signed by {person_name}, who ticked \"I agree\" and typed: {typed}"
    ));
    lines.push(format!("Signed on {when}"));
    lines.push(format!("SHA-256 of the text signed: {hash}"));
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("doc.view")
            .node(company)
            .record(&format!("hr_doc_signature:{signature}")),
    )?;
    Ok(package::pdf(&lines, &[]))
}

/// For the joining page: the documents the hire is asked for and how many are
/// signed (or reviewed), with when the last one was. None when there are none.
pub(crate) fn hire_status(
    conn: &Connection,
    person: Option<i64>,
    company: i64,
    now_ns: u64,
) -> CoreResult<Option<(u32, u32, Option<u64>)>> {
    let Some(person) = person else {
        return Ok(None);
    };
    let mut docs = Vec::new();
    for d in person_docs(conn, person, now_ns, false, false)? {
        if get_doc(conn, d.doc_id)?.0 == company {
            docs.push(d);
        }
    }
    if docs.is_empty() {
        return Ok(None);
    }
    let done: Vec<&PersonDoc> = docs
        .iter()
        .filter(|d| matches!(d.state, State::Signed | State::NewVersion | State::Reviewed))
        .collect();
    let at = done.iter().filter_map(|d| d.done_at_ns).max();
    Ok(Some((docs.len() as u32, done.len() as u32, at)))
}

#[cfg(test)]
mod tests;
