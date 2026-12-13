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
