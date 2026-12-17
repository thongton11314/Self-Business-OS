//! Customer records (#93; decision 0014, amended by 0017 #1; design doc
//! "Customers and sales, B2C", mockup board 16).
//!
//! A customer has a name, phone or email, a home location, consent flags and the
//! visits the point of sale recorded (`pos_order`, through `customer_link`).
//! Staff see first name, last initial and visits. Managers and the owner open the
//! full contact details; every view is audited. Phone and email stay readable in
//! the canister so matching, reminders and export work; matching uses keyed
//! hashes (a blind index) whose key never leaves the canister.
//!
//! Square customers are matched by Square id, then by email, then by phone when
//! exactly one customer with that phone has the same first name (two people often
//! share a family phone). Otherwise a new customer is made.
//!
//! Delete on request wipes the name and contact and keeps the visits, so sales
//! and the books don't change; the point-of-sale id stays linked so the person
//! isn't read back in.

use crate::access::{self, cap, Cap};
use crate::{audit, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// Most customers one list call returns.
pub const MAX_PAGE: u32 = 200;
/// Longest name kept.
const MAX_NAME: usize = 80;

// ---- blind index ----

/// The blind index key, if the canister has made one.
pub fn index_key(conn: &Connection) -> CoreResult<Option<[u8; 32]>> {
    let k: Option<Vec<u8>> = conn
        .query_row("SELECT key FROM customer_key WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(k.and_then(|k| k.try_into().ok()))
}

/// Stores the blind index key once (32 random bytes from the canister). A second
/// call keeps the first key, so indexes never change.
pub fn set_index_key(conn: &Connection, key: &[u8; 32]) -> CoreResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO customer_key (id, key) VALUES (1, ?1)",
        [key.as_slice()],
    )?;
    Ok(())
}

/// HMAC-SHA256 (RFC 2104) of `value` under `key`.
fn hmac(key: &[u8; 32], value: &[u8]) -> Vec<u8> {
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for (i, b) in key.iter().enumerate() {
        ipad[i] ^= b;
        opad[i] ^= b;
    }
    let inner = Sha256::new()
        .chain_update(ipad)
        .chain_update(value)
        .finalize();
    Sha256::new()
        .chain_update(opad)
        .chain_update(inner)
        .finalize()
        .to_vec()
}

fn phone_index(key: &[u8; 32], phone: &str) -> Vec<u8> {
    hmac(key, format!("phone:{phone}").as_bytes())
}

fn email_index(key: &[u8; 32], email: &str) -> Vec<u8> {
    hmac(key, format!("email:{email}").as_bytes())
}

/// The email index, for tests that add a customer directly.
#[cfg(test)]
pub(crate) fn test_email_index(key: &[u8; 32], email: &str) -> Vec<u8> {
    email_index(key, email)
}

/// Digits only with the country code: US numbers of 10 digits get a leading 1.
/// `None` when it doesn't look like a phone number.
pub fn normalize_phone(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    match digits.len() {
        10 => Some(format!("1{digits}")),
        11..=15 => Some(digits),
        _ => None,
    }
}

/// Trimmed and lowercased; `None` unless it has one @ with text on both sides.
pub fn normalize_email(raw: &str) -> Option<String> {
    let e = raw.trim().to_lowercase();
    let (user, domain) = e.split_once('@')?;
    (!user.is_empty() && domain.contains('.') && !domain.contains('@') && e.len() <= 254)
        .then_some(e)
}

fn key_or_err(conn: &Connection) -> CoreResult<[u8; 32]> {
    index_key(conn)?.ok_or_else(|| CoreError::Invalid("customer matching is not ready yet".into()))
}

// ---- access ----

/// True if the caller holds `c` at the place, its company or the organization.
fn allowed_at(conn: &Connection, ctx: &Ctx, c: Cap, unit: i64) -> CoreResult<bool> {
    if access::allows(conn, ctx, c, unit) {
        return Ok(true);
    }
    let entity: Option<Option<i64>> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [unit],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(Some(e)) = entity {
        if access::allows(conn, ctx, c, e) {
            return Ok(true);
        }
    }
    Ok(org::root(conn)?.is_some_and(|r| access::allows(conn, ctx, c, r)))
}

/// The places a customer belongs to: home and every place they visited.
fn places(conn: &Connection, id: i64) -> CoreResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT home_unit_id FROM customer WHERE id = ?1 AND home_unit_id IS NOT NULL
         UNION
         SELECT o.unit_id FROM customer_link l JOIN pos_order o ON o.customer_ref = l.customer_ref
         WHERE l.customer_id = ?1",
    )?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// True if the caller holds `c` for this customer (at any of their places; a
/// customer with no place yet only at the organization).
fn allowed_for(conn: &Connection, ctx: &Ctx, c: Cap, id: i64) -> CoreResult<bool> {
    let ps = places(conn, id)?;
    if ps.is_empty() {
        return Ok(org::root(conn)?.is_some_and(|r| access::allows(conn, ctx, c, r)));
    }
    for p in ps {
        if allowed_at(conn, ctx, c, p)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn require_for(conn: &Connection, ctx: &Ctx, c: Cap, id: i64) -> CoreResult<()> {
    exists(conn, id)?;
    if allowed_for(conn, ctx, c, id)? {
        Ok(())
    } else {
        let _ = audit::record(
            conn,
            ctx,
            &audit::Event::denied(c.key).record(&format!("customer:{id}")),
        );
        Err(CoreError::Denied(c.key.into()))
    }
}

fn exists(conn: &Connection, id: i64) -> CoreResult<()> {
    let ok: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM customer WHERE id = ?1)",
        [id],
        |r| r.get(0),
    )?;
    if ok {
        Ok(())
    } else {
        Err(CoreError::NotFound("that customer".into()))
    }
}

// ---- views ----

/// What staff see: first name, last initial and visits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: i64,
    pub first_name: String,
    pub last_initial: String,
    pub home_unit_id: Option<i64>,
    pub visits: u32,
    pub first_visit: Option<String>,
    pub last_visit: Option<String>,
    pub has_phone: bool,
    pub has_email: bool,
    pub consent_marketing: bool,
    pub consent_reminders: bool,
    pub erased: bool,
}

/// Full contact details, for managers and the owner (each view audited).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub id: i64,
    pub first_name: String,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
}

/// One visit, for the customer page and export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub unit_id: i64,
    pub day: String,
    pub total_cents: i64,
}

const SUMMARY_SQL: &str = "SELECT c.id, c.first_name, c.last_name, c.home_unit_id,
        (SELECT COUNT(*) FROM customer_link l JOIN pos_order o ON o.customer_ref = l.customer_ref WHERE l.customer_id = c.id),
        (SELECT MIN(o.business_day) FROM customer_link l JOIN pos_order o ON o.customer_ref = l.customer_ref WHERE l.customer_id = c.id),
        (SELECT MAX(o.business_day) FROM customer_link l JOIN pos_order o ON o.customer_ref = l.customer_ref WHERE l.customer_id = c.id),
        c.phone IS NOT NULL, c.email IS NOT NULL, c.consent_marketing, c.consent_reminders,
        c.erased_at_ns IS NOT NULL
     FROM customer c";

fn summary_row(r: &rusqlite::Row) -> rusqlite::Result<Summary> {
    let last: String = r.get(2)?;
    Ok(Summary {
        id: r.get(0)?,
        first_name: r.get(1)?,
        last_initial: last
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default(),
        home_unit_id: r.get(3)?,
        visits: r.get(4)?,
        first_visit: r.get(5)?,
        last_visit: r.get(6)?,
        has_phone: r.get(7)?,
        has_email: r.get(8)?,
        consent_marketing: r.get(9)?,
        consent_reminders: r.get(10)?,
        erased: r.get(11)?,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Only customers whose home is this place.
    pub home_unit_id: Option<i64>,
    /// First-name prefix, case ignored.
    pub name: Option<String>,
    pub limit: u32,
    pub offset: u32,
}

/// Customers the caller may see, most recent visit first.
pub fn list(conn: &Connection, ctx: &Ctx, f: &Filter) -> CoreResult<Vec<Summary>> {
    let limit = f.limit.clamp(1, MAX_PAGE) as usize;
    let name = f
        .name
        .as_deref()
        .map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty());
    let mut stmt = conn.prepare_cached(&format!(
        "{SUMMARY_SQL} WHERE (?1 IS NULL OR c.home_unit_id = ?1)
           AND (?2 IS NULL OR lower(c.first_name) LIKE ?2 || '%' ESCAPE '\\')
           AND c.erased_at_ns IS NULL
         ORDER BY 7 DESC, c.id DESC"
    ))?;
    let like = name.map(|n| {
        n.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    });
    let rows = stmt
        .query_map(rusqlite::params![f.home_unit_id, like], summary_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    let mut skipped = 0;
    for s in rows {
        if !allowed_for(conn, ctx, cap::CUSTOMERS_READ, s.id)? {
            continue;
        }
        if skipped < f.offset {
            skipped += 1;
            continue;
        }
        out.push(s);
        if out.len() == limit {
            break;
        }
    }
    if out.is_empty() && f.offset == 0 && !anywhere(conn, ctx, cap::CUSTOMERS_READ)? {
        return Err(CoreError::Denied(cap::CUSTOMERS_READ.key.into()));
    }
    Ok(out)
}

/// Full names of the customers the caller may read, at most `limit` (#201).
pub fn readable_names(conn: &Connection, ctx: &Ctx, limit: usize) -> CoreResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, trim(first_name || ' ' || COALESCE(last_name, '')) FROM customer
         WHERE erased_at_ns IS NULL ORDER BY id DESC",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, name) in rows {
        if out.len() >= limit {
            break;
        }
        if allowed_for(conn, ctx, cap::CUSTOMERS_READ, id)? {
            out.push(name);
        }
    }
    Ok(out)
}

/// True if the caller holds `c` anywhere (so an empty list isn't a denial).
fn anywhere(conn: &Connection, ctx: &Ctx, c: Cap) -> CoreResult<bool> {
    let mut stmt = conn.prepare_cached("SELECT id FROM node WHERE status = 'active'")?;
    let nodes = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(nodes.into_iter().any(|n| access::allows(conn, ctx, c, n)))
}

/// One customer as staff see it, with their visits (newest first, up to 100).
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<(Summary, Vec<Visit>)> {
    require_for(conn, ctx, cap::CUSTOMERS_READ, id)?;
    let s = conn.query_row(&format!("{SUMMARY_SQL} WHERE c.id = ?1"), [id], summary_row)?;
    Ok((s, visits(conn, id, 100)?))
}

fn visits(conn: &Connection, id: i64, limit: u32) -> CoreResult<Vec<Visit>> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.unit_id, o.business_day, o.total_cents FROM customer_link l
         JOIN pos_order o ON o.customer_ref = l.customer_ref
         WHERE l.customer_id = ?1 ORDER BY o.business_day DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map((id, limit), |r| {
        Ok(Visit {
            unit_id: r.get(0)?,
            day: r.get(1)?,
            total_cents: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Opens a customer's contact details. Managers and the owner; every view is
/// audited, so the owner can see who looked at whom.
pub fn contact(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Contact> {
    require_for(conn, ctx, cap::CUSTOMERS_CONTACT, id)?;
    let c = conn.query_row(
        "SELECT id, first_name, last_name, phone, email FROM customer WHERE id = ?1",
        [id],
        |r| {
            Ok(Contact {
                id: r.get(0)?,
                first_name: r.get(1)?,
                last_name: r.get(2)?,
                phone: r.get(3)?,
                email: r.get(4)?,
            })
        },
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.contact_view").record(&format!("customer:{id}")),
    )?;
    Ok(c)
}

/// Finds customers by phone or email (front desk lookup), through the blind
/// index. Managers and the owner; audited with the search's hash, not the text.
pub fn find_by_contact(conn: &Connection, ctx: &Ctx, text: &str) -> CoreResult<Vec<Summary>> {
    if !anywhere(conn, ctx, cap::CUSTOMERS_CONTACT)? {
        return Err(CoreError::Denied(cap::CUSTOMERS_CONTACT.key.into()));
    }
    let key = key_or_err(conn)?;
    let index = if let Some(e) = normalize_email(text) {
        ("email_index", email_index(&key, &e))
    } else if let Some(p) = normalize_phone(text) {
        ("phone_index", phone_index(&key, &p))
    } else {
        return Err(CoreError::Invalid("type a phone number or an email".into()));
    };
    let mut stmt = conn.prepare(&format!(
        "{SUMMARY_SQL} WHERE c.{} = ?1 AND c.erased_at_ns IS NULL ORDER BY c.id",
        index.0
    ))?;
    let rows = stmt
        .query_map([&index.1], summary_row)?
        .collect::<Result<Vec<_>, _>>()?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.find").after(&index.1),
    )?;
    let mut out = Vec::new();
    for s in rows {
        if allowed_for(conn, ctx, cap::CUSTOMERS_CONTACT, s.id)? {
            out.push(s);
        }
    }
    Ok(out)
}

// ---- changes ----

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// `None` adds a customer.
    pub id: Option<i64>,
    pub first_name: String,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub home_unit_id: Option<i64>,
    pub consent_marketing: bool,
    pub consent_reminders: bool,
}

fn clean_name(n: &str) -> String {
    n.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME)
        .collect()
}

fn clean_contact(
    phone: Option<&str>,
    email: Option<&str>,
) -> CoreResult<(Option<String>, Option<String>)> {
    let phone = match phone.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Some(
            normalize_phone(p)
                .ok_or_else(|| CoreError::Invalid("that phone number doesn't look right".into()))?,
        ),
        None => None,
    };
    let email = match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(
            normalize_email(e)
                .ok_or_else(|| CoreError::Invalid("that email doesn't look right".into()))?,
        ),
        None => None,
    };
    Ok((phone, email))
}

/// Adds or changes a customer by hand. Managers and the owner, at the home place.
pub fn save(conn: &Connection, ctx: &Ctx, c: &Input) -> CoreResult<i64> {
    let first = clean_name(&c.first_name);
    if first.is_empty() {
        return Err(CoreError::Invalid("a first name is needed".into()));
    }
    let last = clean_name(&c.last_name);
    let (phone, email) = clean_contact(c.phone.as_deref(), c.email.as_deref())?;
    let home = c
        .home_unit_id
        .ok_or_else(|| CoreError::Invalid("pick the customer's home location".into()))?;
    if !allowed_at(conn, ctx, cap::CUSTOMERS_MANAGE, home)? {
        return Err(CoreError::Denied(cap::CUSTOMERS_MANAGE.key.into()));
    }
    if let Some(id) = c.id {
        require_for(conn, ctx, cap::CUSTOMERS_MANAGE, id)?;
        let erased: bool = conn.query_row(
            "SELECT erased_at_ns IS NOT NULL FROM customer WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        if erased {
            return Err(CoreError::Invalid(
                "that customer was deleted on request".into(),
            ));
        }
    }
    let key = key_or_err(conn)?;
    let pi = phone.as_deref().map(|p| phone_index(&key, p));
    let ei = email.as_deref().map(|e| email_index(&key, e));
    let now = ctx.now_ns as i64;
    let before = match c.id {
        Some(id) => current_consent(conn, id)?,
        None => (false, false),
    };
    let id = match c.id {
        Some(id) => {
            conn.execute(
                "UPDATE customer SET first_name = ?2, last_name = ?3, phone = ?4, email = ?5,
                     phone_index = ?6, email_index = ?7, home_unit_id = ?8,
                     consent_marketing = ?9, consent_reminders = ?10, updated_at_ns = ?11
                 WHERE id = ?1",
                rusqlite::params![
                    id,
                    first,
                    last,
                    phone,
                    email,
                    pi,
                    ei,
                    home,
                    c.consent_marketing,
                    c.consent_reminders,
                    now
                ],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO customer (first_name, last_name, phone, email, phone_index, email_index,
                     home_unit_id, consent_marketing, consent_reminders, created_at_ns, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                rusqlite::params![
                    first, last, phone, email, pi, ei, home,
                    c.consent_marketing, c.consent_reminders, now
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    // Contact values never go in the audit log: only that they changed.
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.save")
            .node(home)
            .record(&format!("customer:{id}"))
            .after(
                format!(
                    "consent_marketing={} consent_reminders={}",
                    c.consent_marketing, c.consent_reminders
                )
                .as_bytes(),
            ),
    )?;
    log_changes(
        conn,
        ctx,
        id,
        before,
        (c.consent_marketing, c.consent_reminders),
        ConsentSource::Staff,
    )?;
    Ok(id)
}

/// Everything kept about a customer, for a request to see their data. Managers
/// and the owner; audited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub contact: Contact,
    pub summary: Summary,
    pub visits: Vec<Visit>,
}

pub fn export(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Export> {
    require_for(conn, ctx, cap::CUSTOMERS_MANAGE, id)?;
    let contact = conn.query_row(
        "SELECT id, first_name, last_name, phone, email FROM customer WHERE id = ?1",
        [id],
        |r| {
            Ok(Contact {
                id: r.get(0)?,
                first_name: r.get(1)?,
                last_name: r.get(2)?,
                phone: r.get(3)?,
                email: r.get(4)?,
            })
        },
    )?;
    let summary = conn.query_row(&format!("{SUMMARY_SQL} WHERE c.id = ?1"), [id], summary_row)?;
    let visits = visits(conn, id, u32::MAX)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.export").record(&format!("customer:{id}")),
    )?;
    Ok(Export {
        contact,
        summary,
        visits,
    })
}

/// Deletes a customer on request: the name and contact are wiped and consent
/// cleared; visits stay (they are sales in the books, with no name). Managers
/// and the owner; audited.
pub fn erase(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    require_for(conn, ctx, cap::CUSTOMERS_MANAGE, id)?;
    let before = current_consent(conn, id)?;
    log_changes(
        conn,
        ctx,
        id,
        before,
        (false, false),
        ConsentSource::DeletedOnRequest,
    )?;
    conn.execute(
        "UPDATE customer SET first_name = 'Deleted', last_name = '', phone = NULL, email = NULL,
             phone_index = NULL, email_index = NULL, consent_marketing = 0,
             consent_reminders = 0, updated_at_ns = ?2, erased_at_ns = ?2
         WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.erase").record(&format!("customer:{id}")),
    )?;
    Ok(())
}

// ---- from the point of sale ----

/// A customer as Square knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PosCustomer {
    /// `pos_order.customer_ref`.
    pub customer_ref: String,
    pub given_name: String,
    pub family_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
}

/// The point-of-sale reference for a customer named in a sales file (#675): a
/// keyed hash of the file's own customer id, else the email, else the phone with
/// the first name (a shared family phone is two people), so the same person gets
/// the same reference in every file and no contact detail is stored on the sale.
/// `None` when the line names nobody usable.
pub fn file_customer_ref(
    key: &[u8; 32],
    reference: Option<&str>,
    first_name: &str,
    email: Option<&str>,
    phone: Option<&str>,
) -> Option<String> {
    let value = if let Some(r) = reference.map(str::trim).filter(|r| !r.is_empty()) {
        format!("ref:{r}")
    } else if let Some(e) = email.and_then(normalize_email) {
        format!("email:{e}")
    } else {
        let p = phone.and_then(normalize_phone)?;
        format!("phone:{p}:{}", clean_name(first_name).to_lowercase())
    };
    let h = hmac(key, format!("file-customer:{value}").as_bytes());
    Some(format!(
        "file:{}",
        h.iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ))
}

/// Point-of-sale customer ids seen on sales with no customer yet (for the timer
/// to fetch), oldest first.
pub fn unlinked_refs(conn: &Connection, limit: u32) -> CoreResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT customer_ref FROM pos_order
         WHERE customer_ref IS NOT NULL
           AND customer_ref NOT IN (SELECT customer_ref FROM customer_link)
         GROUP BY customer_ref ORDER BY MIN(business_day) LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn link(conn: &Connection, r: &str, id: i64) -> CoreResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO customer_link (customer_ref, customer_id) VALUES (?1, ?2)",
        (r, id),
    )?;
    Ok(())
}

/// Candidates by one index, not deleted.
fn by_index(conn: &Connection, column: &str, index: &[u8]) -> CoreResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, first_name FROM customer WHERE {column} = ?1 AND erased_at_ns IS NULL"
    ))?;
    let rows = stmt.query_map([index], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Marks point-of-sale ids the point of sale no longer has (asked for, not
/// returned), so they aren't asked for again. System only.
pub fn mark_missing(
    conn: &Connection,
    ctx: &Ctx,
    asked: &[String],
    found: &[PosCustomer],
) -> CoreResult<()> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system links customers".into()));
    }
    for r in asked {
        if !found.iter().any(|f| &f.customer_ref == r) {
            conn.execute(
                "INSERT OR IGNORE INTO customer_link (customer_ref, customer_id) VALUES (?1, NULL)",
                [r],
            )?;
        }
    }
    Ok(())
}

/// Matches point-of-sale customers to customer records, or adds them. System
/// only (the timer). Returns (matched to an existing customer, added).
pub fn link_pos_customers(
    conn: &Connection,
    ctx: &Ctx,
    found: &[PosCustomer],
) -> CoreResult<(u32, u32)> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system links customers".into()));
    }
    link_customers(conn, ctx, found)
}

/// Matches point-of-sale customers to customer records, or adds them: by an
/// existing link, then email, then a phone only one customer with the same first
/// name has. A reference already linked (also to a deleted customer) is left
/// alone, so a deleted person isn't read back in. Callers check access: the
/// Square timer (system) and the sales file import (`sales.import`, #675).
pub(crate) fn link_customers(
    conn: &Connection,
    ctx: &Ctx,
    found: &[PosCustomer],
) -> CoreResult<(u32, u32)> {
    let key = key_or_err(conn)?;
    let (mut matched, mut added) = (0, 0);
    for p in found {
        let linked: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM customer_link WHERE customer_ref = ?1)",
            [&p.customer_ref],
            |r| r.get(0),
        )?;
        if linked {
            continue;
        }
        let first = clean_name(&p.given_name);
        let last = clean_name(&p.family_name);
        let phone = p.phone.as_deref().and_then(normalize_phone);
        let email = p.email.as_deref().and_then(normalize_email);
        let pi = phone.as_deref().map(|x| phone_index(&key, x));
        let ei = email.as_deref().map(|x| email_index(&key, x));
        let mut target = None;
        if let Some(ei) = &ei {
            if let [(id, _)] = by_index(conn, "email_index", ei)?.as_slice() {
                target = Some(*id);
            }
        }
        if target.is_none() {
            if let Some(pi) = &pi {
                // A shared family phone: only the same first name matches.
                let same: Vec<i64> = by_index(conn, "phone_index", pi)?
                    .into_iter()
                    .filter(|(_, n)| !first.is_empty() && n.eq_ignore_ascii_case(&first))
                    .map(|(id, _)| id)
                    .collect();
                if let [id] = same.as_slice() {
                    target = Some(*id);
                }
            }
        }
        let id = match target {
            Some(id) => {
                // Fill in what the record lacks; never overwrite what staff typed.
                conn.execute(
                    "UPDATE customer SET phone = COALESCE(phone, ?2), phone_index = COALESCE(phone_index, ?3),
                         email = COALESCE(email, ?4), email_index = COALESCE(email_index, ?5),
                         last_name = CASE WHEN last_name = '' THEN ?6 ELSE last_name END,
                         updated_at_ns = ?7
                     WHERE id = ?1",
                    rusqlite::params![id, phone, pi, email, ei, last, ctx.now_ns as i64],
                )?;
                matched += 1;
                id
            }
            None => {
                let home: Option<i64> = conn
                    .query_row(
                        "SELECT unit_id FROM pos_order WHERE customer_ref = ?1
                         ORDER BY business_day LIMIT 1",
                        [&p.customer_ref],
                        |r| r.get(0),
                    )
                    .optional()?;
                let first = if first.is_empty() {
                    "Guest".to_string()
                } else {
                    first
                };
                conn.execute(
                    "INSERT INTO customer (first_name, last_name, phone, email, phone_index,
                         email_index, home_unit_id, created_at_ns, updated_at_ns)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                    rusqlite::params![first, last, phone, email, pi, ei, home, ctx.now_ns as i64],
                )?;
                added += 1;
                conn.last_insert_rowid()
            }
        };
        link(conn, &p.customer_ref, id)?;
    }
    if matched + added > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("customers.link")
                .after(format!("matched={matched} added={added}").as_bytes()),
        )?;
    }
    Ok((matched, added))
}

// ---- consent log (#186) ----

/// What a customer agreed to: marketing (texts and email) or appointment reminders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentKind {
    Marketing,
    Reminders,
}

impl ConsentKind {
    pub fn key(self) -> &'static str {
        match self {
            ConsentKind::Marketing => "marketing",
            ConsentKind::Reminders => "reminders",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "marketing" => Some(ConsentKind::Marketing),
            "reminders" => Some(ConsentKind::Reminders),
            _ => None,
        }
    }
}

/// How a consent was given or withdrawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentSource {
    /// A manager or the owner, on the customer's card.
    Staff,
    /// The customer, on the booking page (Release 2).
    Booking,
    /// The customer replied STOP to a text.
    StopReply,
    /// The customer used the unsubscribe link in a marketing email.
    Unsubscribe,
    /// The customer asked to be deleted.
    DeletedOnRequest,
}

impl ConsentSource {
    pub fn key(self) -> &'static str {
        match self {
            ConsentSource::Staff => "staff",
            ConsentSource::Booking => "booking",
            ConsentSource::StopReply => "stop_reply",
            ConsentSource::Unsubscribe => "unsubscribe",
            ConsentSource::DeletedOnRequest => "deleted_on_request",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        [
            ConsentSource::Staff,
            ConsentSource::Booking,
            ConsentSource::StopReply,
            ConsentSource::Unsubscribe,
            ConsentSource::DeletedOnRequest,
        ]
        .into_iter()
        .find(|s| s.key() == k)
    }
}

/// One row of a customer's consent history. No contact details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentEvent {
    pub kind: ConsentKind,
    pub given: bool,
    pub source: ConsentSource,
    pub at_ns: u64,
    pub recorded_by: String,
}

/// Who a link or a text reply is recorded as.
const UNSUBSCRIBE_ACTOR: &str = "unsubscribe-link";
const STOP_ACTOR: &str = "text-reply";

fn current_consent(conn: &Connection, id: i64) -> CoreResult<(bool, bool)> {
    Ok(conn.query_row(
        "SELECT consent_marketing, consent_reminders FROM customer WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// Logs each consent that changed. Saving the same value again adds nothing.
fn log_changes(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    before: (bool, bool),
    after: (bool, bool),
    source: ConsentSource,
) -> CoreResult<()> {
    for (kind, was, now) in [
        (ConsentKind::Marketing, before.0, after.0),
        (ConsentKind::Reminders, before.1, after.1),
    ] {
        if was == now {
            continue;
        }
        conn.execute(
            "INSERT INTO customer_consent (customer_id, kind, given, source, at_ns, recorded_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                id,
                kind.key(),
                i64::from(now),
                source.key(),
                ctx.now_ns as i64,
                &ctx.actor,
            ),
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok(if now {
                "customers.consent.given"
            } else {
                "customers.consent.withdrawn"
            })
            .record(&format!("customer:{id}"))
            .after(format!("{}|{}", kind.key(), source.key()).as_bytes()),
        )?;
    }
    Ok(())
}

/// Gives or withdraws one consent for a customer. Managers and the owner, where
/// the customer belongs. Recorded as given on the customer's card.
pub fn set_consent(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    kind: ConsentKind,
    given: bool,
) -> CoreResult<()> {
    require_for(conn, ctx, cap::CUSTOMERS_MANAGE, id)?;
    let erased: bool = conn.query_row(
        "SELECT erased_at_ns IS NOT NULL FROM customer WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?;
    if erased && given {
        return Err(CoreError::Invalid(
            "that customer was deleted on request".into(),
        ));
    }
    let before = current_consent(conn, id)?;
    let after = match kind {
        ConsentKind::Marketing => (given, before.1),
        ConsentKind::Reminders => (before.0, given),
    };
    apply_consent(conn, ctx, id, before, after, ConsentSource::Staff)
}

fn apply_consent(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    before: (bool, bool),
    after: (bool, bool),
    source: ConsentSource,
) -> CoreResult<()> {
    conn.execute(
        "UPDATE customer SET consent_marketing = ?2, consent_reminders = ?3, updated_at_ns = ?4
         WHERE id = ?1",
        rusqlite::params![id, after.0, after.1, ctx.now_ns as i64],
    )?;
    log_changes(conn, ctx, id, before, after, source)
}

/// A customer's consent history, newest first. Managers and the owner; audited
/// like other views of a customer's details.
pub fn consent_history(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Vec<ConsentEvent>> {
    require_for(conn, ctx, cap::CUSTOMERS_MANAGE, id)?;
    let mut stmt = conn.prepare_cached(
        "SELECT kind, given, source, at_ns, recorded_by FROM customer_consent
         WHERE customer_id = ?1 ORDER BY at_ns DESC, id DESC",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)? == 1,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)? as u64,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (kind, given, source, at_ns, recorded_by) = row?;
        if let (Some(kind), Some(source)) = (
            ConsentKind::from_key(&kind),
            ConsentSource::from_key(&source),
        ) {
            out.push(ConsentEvent {
                kind,
                given,
                source,
                at_ns,
                recorded_by,
            });
        }
    }
    Ok(out)
}

/// True if the customer may be sent this kind of message now: consent given and
/// not deleted on request. Customer messaging checks this before every send.
pub fn may_message(conn: &Connection, id: i64, kind: ConsentKind) -> CoreResult<bool> {
    let row: Option<(bool, bool, bool)> = conn
        .query_row(
            "SELECT consent_marketing, consent_reminders, erased_at_ns IS NOT NULL
             FROM customer WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((m, r, erased)) => {
            !erased
                && match kind {
                    ConsentKind::Marketing => m,
                    ConsentKind::Reminders => r,
                }
        }
        None => false,
    })
}

fn unsubscribe_mac(key: &[u8; 32], id: i64) -> String {
    hmac(key, format!("unsubscribe:{id}").as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The token for a customer's unsubscribe link: the id and a keyed check, so a
/// link can't be guessed or changed to another customer's.
pub fn unsubscribe_token(conn: &Connection, id: i64) -> CoreResult<String> {
    exists(conn, id)?;
    Ok(format!("{id}.{}", unsubscribe_mac(&key_or_err(conn)?, id)))
}

/// Withdraws marketing consent from an unsubscribe link. Anyone holding the link
/// may use it; a wrong or changed token is refused. Using it twice is fine.
pub fn unsubscribe(conn: &Connection, now_ns: u64, token: &str) -> CoreResult<()> {
    let bad = || CoreError::Invalid("that unsubscribe link isn't valid".into());
    let (id, mac) = token.trim().split_once('.').ok_or_else(bad)?;
    let id: i64 = id.parse().map_err(|_| bad())?;
    let key = key_or_err(conn)?;
    let want = unsubscribe_mac(&key, id);
    // Same length and compared in full, so timing says nothing about the key.
    if mac.len() != want.len()
        || mac
            .bytes()
            .zip(want.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            != 0
    {
        return Err(bad());
    }
    exists(conn, id).map_err(|_| bad())?;
    let ctx = Ctx {
        actor: UNSUBSCRIBE_ACTOR.into(),
        now_ns,
    };
    let before = current_consent(conn, id)?;
    apply_consent(
        conn,
        &ctx,
        id,
        before,
        (false, before.1),
        ConsentSource::Unsubscribe,
    )
}

/// Withdraws text consent for every customer with this phone after a STOP reply.
/// A shared family phone stops texts to everyone on it: the person replying owns
/// the number. Returns how many customers changed.
pub fn stop_reply(conn: &Connection, now_ns: u64, phone: &str) -> CoreResult<u32> {
    let Some(phone) = normalize_phone(phone) else {
        return Ok(0);
    };
    let key = key_or_err(conn)?;
    let ids: Vec<i64> = conn
        .prepare_cached("SELECT id FROM customer WHERE phone_index = ?1 AND erased_at_ns IS NULL")?
        .query_map([phone_index(&key, &phone)], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let ctx = Ctx {
        actor: STOP_ACTOR.into(),
        now_ns,
    };
    let mut n = 0;
    for id in ids {
        let before = current_consent(conn, id)?;
        if before != (false, false) {
            apply_consent(
                conn,
                &ctx,
                id,
                before,
                (false, false),
                ConsentSource::StopReply,
            )?;
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER, NOW, OWNER, STAFF};

    const KEY: [u8; 32] = [7; 32];

    fn order(s: &Sample, unit: i64, id: &str, day: &str, cref: &str) {
        s.conn
            .execute(
                "INSERT INTO pos_order (unit_id, external_id, business_day, customer_ref, total_cents)
                 VALUES (?1, ?2, ?3, ?4, 5000)",
                rusqlite::params![unit, id, day, cref],
            )
            .unwrap();
    }

    fn pos(
        r: &str,
        first: &str,
        last: &str,
        phone: Option<&str>,
        email: Option<&str>,
    ) -> PosCustomer {
        PosCustomer {
            customer_ref: r.into(),
            given_name: first.into(),
            family_name: last.into(),
            phone: phone.map(Into::into),
            email: email.map(Into::into),
        }
    }

    fn setup() -> Sample {
        let s = sample();
        set_index_key(&s.conn, &KEY).unwrap();
        set_index_key(&s.conn, &[9; 32]).unwrap();
        assert_eq!(
            index_key(&s.conn).unwrap(),
            Some(KEY),
            "the first key stays"
        );
        order(&s, s.location_1, "O1", "2026-05-01", "SQ-ANNA");
        order(&s, s.location_1, "O2", "2026-05-08", "SQ-ANNA");
        order(&s, s.location_1, "O3", "2026-05-02", "SQ-BEN");
        order(&s, s.location_2, "O4", "2026-05-03", "SQ-ZOE");
        s
    }

    fn sys() -> Ctx {
        Ctx::system(NOW)
    }

    fn hand_added(s: &Sample, phone: &str, first: &str, reminders: bool) -> i64 {
        save(
            &s.conn,
            &ctx(MANAGER),
            &Input {
                first_name: first.into(),
                phone: Some(phone.into()),
                home_unit_id: Some(s.location_1),
                consent_reminders: reminders,
                consent_marketing: true,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn each_consent_change_is_logged_once_with_its_source() {
        let s = setup();
        let id = hand_added(&s, "312 555 0101", "Mai", true);
        let h = consent_history(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(h.len(), 2);
        assert!(h
            .iter()
            .all(|e| e.given && e.source == ConsentSource::Staff));
        assert!(h.iter().all(|e| e.recorded_by == MANAGER && e.at_ns == NOW));
        // Recording the same value again adds nothing.
        set_consent(&s.conn, &ctx(MANAGER), id, ConsentKind::Reminders, true).unwrap();
        assert_eq!(
            consent_history(&s.conn, &ctx(MANAGER), id).unwrap().len(),
            2
        );
        // Withdrawn, then given again: both kept.
        set_consent(&s.conn, &ctx(MANAGER), id, ConsentKind::Reminders, false).unwrap();
        set_consent(&s.conn, &ctx(MANAGER), id, ConsentKind::Reminders, true).unwrap();
        let h = consent_history(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(h.len(), 4);
        assert!(may_message(&s.conn, id, ConsentKind::Reminders).unwrap());
        // Staff see the customer but not the consent log, and can't change it.
        assert!(matches!(
            consent_history(&s.conn, &ctx(STAFF), id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            set_consent(&s.conn, &ctx(STAFF), id, ConsentKind::Marketing, false),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn the_unsubscribe_link_withdraws_marketing_and_cannot_be_forged() {
        let s = setup();
        let id = hand_added(&s, "312 555 0102", "Lan", true);
        let other = hand_added(&s, "312 555 0103", "Tuan", true);
        let token = unsubscribe_token(&s.conn, id).unwrap();
        // Another customer's id with this check, or a changed check, is refused.
        let (_, mac) = token.split_once('.').unwrap();
        for bad in [
            format!("{other}.{mac}"),
            format!("{id}.{}", "0".repeat(32)),
            format!("{id}.{}", &mac[..10]),
            "nonsense".into(),
            format!("{id}"),
        ] {
            assert!(matches!(
                unsubscribe(&s.conn, NOW, &bad),
                Err(CoreError::Invalid(_))
            ));
        }
        assert!(may_message(&s.conn, other, ConsentKind::Marketing).unwrap());
        unsubscribe(&s.conn, NOW + 1, &token).unwrap();
        unsubscribe(&s.conn, NOW + 2, &token).unwrap();
        assert!(!may_message(&s.conn, id, ConsentKind::Marketing).unwrap());
        assert!(may_message(&s.conn, id, ConsentKind::Reminders).unwrap());
        let h = consent_history(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(h[0].source, ConsentSource::Unsubscribe);
        assert!(!h[0].given && h[0].kind == ConsentKind::Marketing);
        assert_eq!(h.len(), 3, "the second click adds nothing");
    }

    #[test]
    fn a_stop_reply_stops_texts_to_everyone_on_that_phone() {
        let s = setup();
        let mom = hand_added(&s, "312 555 0104", "Hoa", true);
        let kid = hand_added(&s, "(312) 555-0104", "Minh", false);
        let other = hand_added(&s, "312 555 0105", "Bao", true);
        assert_eq!(stop_reply(&s.conn, NOW, "+1 312 555 0104").unwrap(), 2);
        for id in [mom, kid] {
            assert!(!may_message(&s.conn, id, ConsentKind::Marketing).unwrap());
            assert!(!may_message(&s.conn, id, ConsentKind::Reminders).unwrap());
        }
        assert!(may_message(&s.conn, other, ConsentKind::Marketing).unwrap());
        let h = consent_history(&s.conn, &ctx(MANAGER), mom).unwrap();
        assert!(h[..2]
            .iter()
            .all(|e| !e.given && e.source == ConsentSource::StopReply));
        assert_eq!(stop_reply(&s.conn, NOW, "312 555 0104").unwrap(), 0);
        assert_eq!(stop_reply(&s.conn, NOW, "not a phone").unwrap(), 0);
    }

    #[test]
    fn a_deleted_customer_keeps_a_consent_log_with_no_contact_details() {
        let s = setup();
        let id = hand_added(&s, "312 555 0106", "Thu", true);
        erase(&s.conn, &ctx(MANAGER), id).unwrap();
        assert!(!may_message(&s.conn, id, ConsentKind::Reminders).unwrap());
        let h = consent_history(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(h.len(), 4);
        assert!(h[..2]
            .iter()
            .all(|e| !e.given && e.source == ConsentSource::DeletedOnRequest));
        // The table has no column that could hold a name or contact.
        let cols: Vec<String> = s
            .conn
            .prepare("SELECT name FROM pragma_table_info('customer_consent')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            cols,
            [
                "id",
                "customer_id",
                "kind",
                "given",
                "source",
                "at_ns",
                "recorded_by"
            ]
        );
        assert!(matches!(
            set_consent(&s.conn, &ctx(MANAGER), id, ConsentKind::Marketing, true),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn hmac_is_standard_and_normalizing_is_strict() {
        // Checked against Python's hmac module with the same key and message.
        let hex: String = hmac(&[0x0b; 32], b"Hi There")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            hex,
            "198a607eb44bfbc69903a0f1cf2bbdc5ba0aa3f3d9ae3c1c7a3b1696a0b68cf7"
        );
        assert_ne!(
            hmac(&[0x0b; 32], b"Hi There"),
            hmac(&[0x0c; 32], b"Hi There")
        );
        assert_eq!(
            normalize_phone("(312) 555-0101").as_deref(),
            Some("13125550101")
        );
        assert_eq!(
            normalize_phone("+44 20 7946 0958").as_deref(),
            Some("442079460958")
        );
        assert_eq!(normalize_phone("555-0101"), None);
        assert_eq!(
            normalize_email(" Anna@Example.COM ").as_deref(),
            Some("anna@example.com")
        );
        assert_eq!(normalize_email("anna@"), None);
    }

    #[test]
    fn staff_see_first_name_last_initial_and_visits_only() {
        let s = setup();
        let (m, a) = link_pos_customers(
            &s.conn,
            &sys(),
            &[
                pos(
                    "SQ-ANNA",
                    "Anna",
                    "Nguyen",
                    Some("312-555-0101"),
                    Some("anna@example.com"),
                ),
                pos("SQ-BEN", "Ben", "", None, None),
                pos("SQ-ZOE", "Zoe", "Tran", Some("3125550199"), None),
            ],
        )
        .unwrap();
        assert_eq!((m, a), (0, 3));
        let rows = list(
            &s.conn,
            &ctx(STAFF),
            &Filter {
                limit: 50,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            rows.len(),
            2,
            "staff at location 1 don't see location 2's customers"
        );
        let anna = &rows[0];
        assert_eq!(
            (anna.first_name.as_str(), anna.last_initial.as_str()),
            ("Anna", "N")
        );
        assert_eq!(anna.visits, 2);
        assert_eq!(anna.last_visit.as_deref(), Some("2026-05-08"));
        assert!(anna.has_phone && anna.has_email);
        // Staff can't open contact details, export or delete; the try is audited.
        assert!(matches!(
            contact(&s.conn, &ctx(STAFF), anna.id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            export(&s.conn, &ctx(STAFF), anna.id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            erase(&s.conn, &ctx(STAFF), anna.id),
            Err(CoreError::Denied(_))
        ));
        let denied: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'customers.contact' AND outcome = 'denied'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denied, 1);
        // Accountants don't see customers at all.
        assert!(list(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Filter {
                limit: 50,
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn a_manager_opening_contact_details_is_logged() {
        let s = setup();
        link_pos_customers(
            &s.conn,
            &sys(),
            &[pos(
                "SQ-ANNA",
                "Anna",
                "Nguyen",
                Some("312-555-0101"),
                Some("anna@example.com"),
            )],
        )
        .unwrap();
        let id = list(
            &s.conn,
            &ctx(MANAGER),
            &Filter {
                limit: 5,
                ..Default::default()
            },
        )
        .unwrap()[0]
            .id;
        let c = contact(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(c.phone.as_deref(), Some("13125550101"));
        assert_eq!(c.email.as_deref(), Some("anna@example.com"));
        let (actor, record): (String, String) = s
            .conn
            .query_row(
                "SELECT actor, record FROM audit_event WHERE action = 'customers.contact_view'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(actor, MANAGER);
        assert_eq!(record, format!("customer:{id}"));
        // The owner opens it too (from the organization).
        assert!(contact(&s.conn, &ctx(OWNER), id).is_ok());
        // Front desk lookup by phone finds her.
        let found = find_by_contact(&s.conn, &ctx(MANAGER), "(312) 555-0101").unwrap();
        assert_eq!(found.len(), 1);
        assert!(find_by_contact(&s.conn, &ctx(STAFF), "(312) 555-0101").is_err());
    }

    #[test]
    fn two_customers_sharing_a_phone_stay_two() {
        let s = setup();
        order(&s, s.location_1, "O5", "2026-05-09", "SQ-ANNA-2");
        order(&s, s.location_1, "O6", "2026-05-09", "SQ-MAI");
        link_pos_customers(
            &s.conn,
            &sys(),
            &[pos("SQ-ANNA", "Anna", "Nguyen", Some("312-555-0101"), None)],
        )
        .unwrap();
        // Same phone, other first name: a family member, a new customer.
        // Same phone and first name (second Square id): the same person.
        let (m, a) = link_pos_customers(
            &s.conn,
            &sys(),
            &[
                pos("SQ-MAI", "Mai", "Nguyen", Some("312-555-0101"), None),
                pos(
                    "SQ-ANNA-2",
                    "anna",
                    "",
                    Some("+1 312 555 0101"),
                    Some("anna@example.com"),
                ),
            ],
        )
        .unwrap();
        assert_eq!((m, a), (1, 1));
        let all = list(
            &s.conn,
            &ctx(MANAGER),
            &Filter {
                limit: 50,
                ..Default::default()
            },
        )
        .unwrap();
        let anna = all.iter().find(|c| c.first_name == "Anna").unwrap();
        assert_eq!(anna.visits, 3, "both Square ids count");
        assert!(anna.has_email, "the email filled in");
        assert!(all.iter().any(|c| c.first_name == "Mai"));
        assert_eq!(
            find_by_contact(&s.conn, &ctx(MANAGER), "3125550101")
                .unwrap()
                .len(),
            2
        );
        // Matching runs once per id.
        assert_eq!(
            unlinked_refs(&s.conn, 10).unwrap(),
            vec!["SQ-BEN".to_string(), "SQ-ZOE".to_string()]
        );
    }

    #[test]
    fn export_and_delete_on_request_keep_the_books() {
        let s = setup();
        link_pos_customers(
            &s.conn,
            &sys(),
            &[pos(
                "SQ-ANNA",
                "Anna",
                "Nguyen",
                Some("312-555-0101"),
                Some("anna@example.com"),
            )],
        )
        .unwrap();
        let id = list(
            &s.conn,
            &ctx(MANAGER),
            &Filter {
                limit: 5,
                ..Default::default()
            },
        )
        .unwrap()[0]
            .id;
        let e = export(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(e.visits.len(), 2);
        assert_eq!(e.contact.last_name, "Nguyen");
        erase(&s.conn, &ctx(MANAGER), id).unwrap();
        let (sum, visits) = get(&s.conn, &ctx(MANAGER), id).unwrap();
        assert!(sum.erased);
        assert_eq!(sum.first_name, "Deleted");
        assert!(!sum.has_phone && !sum.has_email);
        assert_eq!(visits.len(), 2, "sales stay, without a name");
        let orders: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM pos_order", [], |r| r.get(0))
            .unwrap();
        assert_eq!(orders, 4);
        assert!(find_by_contact(&s.conn, &ctx(MANAGER), "anna@example.com")
            .unwrap()
            .is_empty());
        assert!(
            !unlinked_refs(&s.conn, 10)
                .unwrap()
                .contains(&"SQ-ANNA".to_string()),
            "not read back in"
        );
        assert!(list(
            &s.conn,
            &ctx(MANAGER),
            &Filter {
                limit: 5,
                ..Default::default()
            }
        )
        .unwrap()
        .iter()
        .all(|c| c.id != id));
        let audit: Vec<String> = s
            .conn
            .prepare("SELECT action FROM audit_event WHERE record = ?1 ORDER BY id")
            .unwrap()
            .query_map([format!("customer:{id}")], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(audit.contains(&"customers.export".to_string()));
        assert!(audit.contains(&"customers.erase".to_string()));
    }

    #[test]
    fn managers_add_customers_by_hand_with_consent() {
        let s = setup();
        let id = save(
            &s.conn,
            &ctx(MANAGER),
            &Input {
                first_name: "  Linh  ".into(),
                last_name: "Pham".into(),
                phone: Some("312.555.0123".into()),
                home_unit_id: Some(s.location_1),
                consent_reminders: true,
                ..Default::default()
            },
        )
        .unwrap();
        let (sum, _) = get(&s.conn, &ctx(STAFF), id).unwrap();
        assert_eq!(sum.first_name, "Linh");
        assert!(sum.consent_reminders && !sum.consent_marketing);
        assert!(matches!(
            save(
                &s.conn,
                &ctx(MANAGER),
                &Input {
                    first_name: "X".into(),
                    home_unit_id: Some(s.location_2),
                    ..Default::default()
                }
            ),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            save(
                &s.conn,
                &ctx(MANAGER),
                &Input {
                    first_name: "X".into(),
                    phone: Some("12".into()),
                    home_unit_id: Some(s.location_1),
                    ..Default::default()
                }
            ),
            Err(CoreError::Invalid(_))
        ));
        // A Square customer with that phone and name joins the same record.
        order(&s, s.location_1, "O9", "2026-05-10", "SQ-LINH");
        let (m, _) = link_pos_customers(
            &s.conn,
            &sys(),
            &[pos("SQ-LINH", "Linh", "P", Some("3125550123"), None)],
        )
        .unwrap();
        assert_eq!(m, 1);
        assert_eq!(get(&s.conn, &ctx(STAFF), id).unwrap().0.visits, 1);
        assert!(
            link_pos_customers(&s.conn, &ctx(MANAGER), &[]).is_err(),
            "system only"
        );
    }
}
