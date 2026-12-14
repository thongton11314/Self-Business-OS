//! Audit search and "search everything" (#72; design doc module 14 and
//! "Audit", decision 0002 #16, mockup board 10).
//!
//! Both read only what the caller's grants allow. The audit trail is searched
//! by people with `audit.read`, limited to events at the places they hold it
//! (events with no place, such as sign-ins, only for those who hold it at the
//! top). Search everything looks across people, customers, vendors, clients,
//! bills, invoices, claims and files, checking each hit the same way its own
//! screen does, so staff see only their own records.

use crate::access::{self, cap, Grant};
use crate::{bills, claims, customers, files, people, CoreError, CoreResult, Ctx};
use rusqlite::Connection;
use std::collections::BTreeSet;

pub const PAGE: u32 = 100;
const MAX_PAGE: u32 = 500;
/// Hits of one kind in search everything.
const PER_KIND: usize = 8;
const MIN_TEXT: usize = 2;
const MAX_TEXT: usize = 80;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditQuery {
    /// Only this place and below.
    pub node_id: Option<i64>,
    /// Only this person (principal).
    pub actor: Option<String>,
    /// Action prefix, like `bill.` or `access.grant`.
    pub action: Option<String>,
    /// Exact record, like `bill:12`.
    pub record: Option<String>,
    pub from_ns: Option<u64>,
    pub to_ns: Option<u64>,
    pub denied_only: bool,
    /// Events older than this id (paging, newest first).
    pub before_id: Option<i64>,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    pub id: i64,
    pub at_ns: u64,
    pub actor: String,
    pub actor_name: Option<String>,
    pub node_id: Option<i64>,
    pub node_name: Option<String>,
    pub action: String,
    pub record: Option<String>,
    pub denied: bool,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditPage {
    pub rows: Vec<AuditRow>,
    /// Pass as `before_id` for the next page; none at the end.
    pub next: Option<i64>,
}

/// Every place where the caller holds `c`, and whether they hold it at the top.
fn places_with(
    conn: &Connection,
    grants: &[Grant],
    c: access::Cap,
) -> CoreResult<(BTreeSet<i64>, bool)> {
    let mut out = BTreeSet::new();
    let mut top = false;
    let mut stmt = conn.prepare_cached("SELECT id, parent_id FROM node")?;
    let nodes: Vec<(i64, Option<i64>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, parent) in nodes {
        let anc = access::ancestors(conn, id)?;
        if access::grants_allow(grants, c, &anc) {
            out.insert(id);
            if parent.is_none() {
                top = true;
            }
        }
    }
    Ok((out, top))
}

fn ids(set: &BTreeSet<i64>) -> String {
    set.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Audit events the caller may read, newest first.
pub fn audit(conn: &Connection, ctx: &Ctx, q: &AuditQuery) -> CoreResult<AuditPage> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let (mut places, top) = places_with(conn, &grants, cap::AUDIT_READ)?;
    if places.is_empty() {
        return Err(CoreError::Denied("audit.read".into()));
    }
    let mut no_place = top;
    if let Some(n) = q.node_id {
        access::authorize(conn, ctx, cap::AUDIT_READ, n)?;
        let mut stmt = conn.prepare_cached(
            "WITH RECURSIVE below(id) AS (SELECT ?1 UNION ALL SELECT n.id FROM node n JOIN below b ON n.parent_id = b.id)
             SELECT id FROM below",
        )?;
        let under: BTreeSet<i64> = stmt
            .query_map([n], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        places = places.intersection(&under).copied().collect();
        no_place = false;
    }
    let limit = if q.limit == 0 {
        PAGE
    } else {
        q.limit.min(MAX_PAGE)
    };
    // Ids come from the database, so formatting them in is safe.
    let scope = if no_place {
        format!("(e.node_id IN ({}) OR e.node_id IS NULL)", ids(&places))
    } else {
        format!("e.node_id IN ({})", ids(&places))
    };
    let sql = format!(
        "SELECT e.id, e.at_ns, e.actor, p.display_name, e.node_id, n.name, e.action, e.record, e.outcome,
                e.before_digest IS NOT NULL OR e.after_digest IS NOT NULL
         FROM audit_event e
         LEFT JOIN person p ON p.principal = e.actor
         LEFT JOIN node n ON n.id = e.node_id
         WHERE {scope}
           AND (?1 IS NULL OR e.actor = ?1)
           AND (?2 IS NULL OR e.action = ?2 OR e.action LIKE ?2 || '%' ESCAPE '\\')
           AND (?3 IS NULL OR e.record = ?3)
           AND (?4 IS NULL OR e.at_ns >= ?4)
           AND (?5 IS NULL OR e.at_ns < ?5)
           AND (?6 = 0 OR e.outcome = 'denied')
           AND (?7 IS NULL OR e.id < ?7)
         ORDER BY e.id DESC LIMIT ?8"
    );
    let action = q.action.as_deref().map(|a| {
        a.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    });
    let mut stmt = conn.prepare(&sql)?;
    let rows: Vec<AuditRow> = stmt
        .query_map(
            rusqlite::params![
                q.actor,
                action,
                q.record,
                q.from_ns.map(|v| v as i64),
                q.to_ns.map(|v| v as i64),
                q.denied_only as i64,
                q.before_id,
                limit as i64 + 1,
            ],
            |r| {
                Ok(AuditRow {
                    id: r.get(0)?,
                    at_ns: r.get::<_, i64>(1)? as u64,
                    actor: r.get(2)?,
                    actor_name: r.get(3)?,
                    node_id: r.get(4)?,
                    node_name: r.get(5)?,
                    action: r.get(6)?,
                    record: r.get(7)?,
                    denied: r.get::<_, String>(8)? == "denied",
                    changed: r.get(9)?,
                })
            },
        )?
        .collect::<Result<_, _>>()?;
    let mut rows = rows;
    let next = if rows.len() > limit as usize {
        rows.truncate(limit as usize);
        rows.last().map(|r| r.id)
    } else {
        None
    };
    Ok(AuditPage { rows, next })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HitKind {
    Person,
    Customer,
    Vendor,
    Client,
    Bill,
    Invoice,
    Claim,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub kind: HitKind,
    pub id: i64,
    pub title: String,
    pub detail: String,
    /// The place the record belongs to, if it has one.
    pub node_id: Option<i64>,
}

/// Parses "$1,234.50" or "1234.5" as cents.
fn cents_of(text: &str) -> Option<i64> {
    let t: String = text
        .chars()
        .filter(|c| !matches!(c, '$' | ',' | ' '))
        .collect();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let (whole, frac) = t.split_once('.').unwrap_or((&t, ""));
    if frac.len() > 2 || whole.is_empty() && frac.is_empty() {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let frac: i64 = format!("{frac:0<2}").parse().ok()?;
    whole.checked_mul(100)?.checked_add(frac)
}

fn money(cents: i64) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

fn like(text: &str) -> String {
    format!(
        "%{}%",
        text.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

/// One search across everything the caller may read, grouped by kind.
pub fn everything(conn: &Connection, ctx: &Ctx, text: &str) -> CoreResult<Vec<Hit>> {
    let text = text.trim();
    let n = text.chars().count();
    if !(MIN_TEXT..=MAX_TEXT).contains(&n) {
        return Err(CoreError::Invalid(format!(
            "search for {MIN_TEXT} to {MAX_TEXT} characters"
        )));
    }
    if ctx.actor == access::ANONYMOUS || ctx.actor == crate::audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let lower = text.to_lowercase();
    let pat = like(text);
    let amount = cents_of(text);
    let mut out = Vec::new();

    // People: the directory already limits who the caller sees.
    if let Ok(list) = people::directory(conn, ctx, None) {
        for p in list
            .into_iter()
            .filter(|p| p.display_name.to_lowercase().contains(&lower))
            .take(PER_KIND)
        {
            let job = p
                .jobs
                .first()
                .and_then(|j| j.job_title.clone())
                .unwrap_or_default();
            out.push(Hit {
                kind: HitKind::Person,
                id: p.id,
                title: p.display_name,
                detail: job,
                node_id: None,
            });
        }
    }

    // Customers: first-name prefix, as on the Customers screen.
    let f = customers::Filter {
        home_unit_id: None,
        name: Some(text.to_string()),
        limit: PER_KIND as u32,
        offset: 0,
    };
    if let Ok(list) = customers::list(conn, ctx, &f) {
        for c in list {
            let title = format!("{} {}", c.first_name, c.last_initial)
                .trim()
                .to_string();
            out.push(Hit {
                kind: HitKind::Customer,
                id: c.id,
                title,
                detail: format!("{} visits", c.visits),
                node_id: c.home_unit_id,
            });
        }
    }

    let (books, _) = places_with(conn, &grants, cap::LEDGER_READ)?;
    if !books.is_empty() {
        for (kind, table) in [(HitKind::Vendor, "vendor"), (HitKind::Client, "client")] {
            let mut stmt = conn.prepare_cached(&format!(
                "SELECT t.id, t.name, t.legal_entity_id, n.name FROM {table} t JOIN node n ON n.id = t.legal_entity_id
                 WHERE lower(t.name) LIKE ?1 ESCAPE '\\' ORDER BY lower(t.name) LIMIT 50"
            ))?;
            let rows: Vec<(i64, String, i64, String)> = stmt
                .query_map([&pat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<Result<_, _>>()?;
            for (id, name, entity, company) in rows
                .into_iter()
                .filter(|r| books.contains(&r.2))
                .take(PER_KIND)
            {
                out.push(Hit {
                    kind,
                    id,
                    title: name,
                    detail: company,
                    node_id: Some(entity),
                });
            }
        }
        // Client job sites by name or address (#330), as the client they belong to.
        let mut stmt = conn.prepare_cached(
            "SELECT c.id, c.name, c.legal_entity_id, s.name, s.address FROM client_site s JOIN client c ON c.id = s.client_id
             WHERE s.archived = 0 AND c.archived = 0
               AND (lower(s.name) LIKE ?1 ESCAPE '\\' OR lower(s.address) LIKE ?1 ESCAPE '\\')
             ORDER BY lower(c.name), s.id LIMIT 50",
        )?;
        let rows: Vec<(i64, String, i64, String, String)> = stmt
            .query_map([&pat], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<Result<_, _>>()?;
        for (id, name, entity, site, address) in rows
            .into_iter()
            .filter(|r| books.contains(&r.2))
            .take(PER_KIND)
        {
            if out.iter().any(|h| h.kind == HitKind::Client && h.id == id) {
                continue;
            }
            out.push(Hit {
                kind: HitKind::Client,
                id,
                title: name,
                detail: format!("Job site: {site} · {address}"),
                node_id: Some(entity),
            });
        }
    }

    // Bills by vendor, reference or amount; each checked like the bill screen.
    let mut stmt = conn.prepare_cached(
        "SELECT b.id FROM bill b JOIN vendor v ON v.id = b.vendor_id
         WHERE b.status != 'void' AND (lower(v.name) LIKE ?1 ESCAPE '\\' OR lower(coalesce(b.vendor_ref, '')) LIKE ?1 ESCAPE '\\' OR b.total_cents = ?2)
         ORDER BY b.id DESC LIMIT 50",
    )?;
    let bill_ids: Vec<i64> = stmt
        .query_map(rusqlite::params![&pat, amount], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for b in bill_ids
        .into_iter()
        .filter_map(|id| bills::get(conn, ctx, id).ok())
        .take(PER_KIND)
    {
        out.push(Hit {
            kind: HitKind::Bill,
            id: b.id,
            title: format!("{} {}", b.vendor_name, money(b.total_cents)),
            detail: format!("Due {}", b.due_date),
            node_id: Some(b.unit_id),
        });
    }

    // Invoices by client, number or amount; the books team only.
    if !books.is_empty() {
        let number: Option<i64> = text.trim_start_matches('#').parse().ok();
        let mut stmt = conn.prepare_cached(
            "SELECT i.id, i.number, c.name, i.total_cents, i.status, i.legal_entity_id, i.unit_id FROM invoice i JOIN client c ON c.id = i.client_id
             WHERE i.status != 'void' AND (lower(c.name) LIKE ?1 ESCAPE '\\' OR i.number = ?2 OR i.total_cents = ?3)
             ORDER BY i.id DESC LIMIT 50",
        )?;
        type Row = (i64, Option<i64>, String, i64, String, i64, i64);
        let rows: Vec<Row> = stmt
            .query_map(rusqlite::params![&pat, number, amount], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        for (id, number, client, total, status, _, unit) in rows
            .into_iter()
            .filter(|r| books.contains(&r.5))
            .take(PER_KIND)
        {
            let title = match number {
                Some(n) => format!("Invoice #{n} {client}"),
                None => format!("Draft invoice {client}"),
            };
            out.push(Hit {
                kind: HitKind::Invoice,
                id,
                title,
                detail: format!("{} {status}", money(total)),
                node_id: Some(unit),
            });
        }
    }

    // Claims: the claimant's own, and reviewers' at their places.
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM claim WHERE lower(vendor) LIKE ?1 ESCAPE '\\' OR lower(coalesce(note, '')) LIKE ?1 ESCAPE '\\' OR amount_cents = ?2
         ORDER BY id DESC LIMIT 50",
    )?;
    let claim_ids: Vec<i64> = stmt
        .query_map(rusqlite::params![&pat, amount], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for c in claim_ids
        .into_iter()
        .filter_map(|id| claims::get(conn, ctx, id).ok())
        .take(PER_KIND)
    {
        out.push(Hit {
            kind: HitKind::Claim,
            id: c.id,
            title: format!("{} {}", c.vendor, money(c.amount_cents)),
            detail: format!("{} on {}", c.person_name, c.spent_on),
            node_id: Some(c.location_id),
        });
    }

    // Files by name: the owner's, the books team's, and receipts' reviewers.
    let mut stmt = conn.prepare_cached("SELECT id FROM file WHERE status = 'stored' AND lower(name) LIKE ?1 ESCAPE '\\' ORDER BY id DESC LIMIT 50")?;
    let file_ids: Vec<i64> = stmt
        .query_map([&pat], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut shown = 0;
    for id in file_ids {
        if shown == PER_KIND {
            break;
        }
        let f = files::get(conn, id)?;
        if files::may_read(conn, ctx, &f)? {
            shown += 1;
            out.push(Hit {
                kind: HitKind::File,
                id: f.id,
                title: f.name,
                detail: f.mime,
                node_id: Some(f.node_id),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::audit::{self, Event};
    use crate::fixture::{give, sample, ADMIN, CPA, OWNER, STAFF};

    use crate::fixture::NOW;

    fn at(who: &str) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: NOW,
        }
    }

    #[test]
    fn the_cpa_sees_events_for_their_companies_only() {
        let s = sample();
        let cpa_b = "fffff-fffff";
        give(&s.conn, ADMIN, cpa_b, Role::Cpa, s.company_b, Mode::Oversee);
        audit::record(
            &s.conn,
            &at(OWNER),
            &Event::ok("bill.approve")
                .node(s.location_1)
                .record("bill:1"),
        )
        .unwrap();
        audit::record(
            &s.conn,
            &at(OWNER),
            &Event::ok("bill.approve")
                .node(s.location_3)
                .record("bill:2"),
        )
        .unwrap();
        audit::record(&s.conn, &at(OWNER), &Event::ok("session.sign_in")).unwrap();
        let q = AuditQuery {
            action: Some("bill.".into()),
            ..Default::default()
        };
        let page = audit(&s.conn, &at(cpa_b), &q).unwrap();
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].record.as_deref(), Some("bill:2"));
        // Events with no place: only those who hold audit.read at the top.
        let all = audit(&s.conn, &at(cpa_b), &AuditQuery::default()).unwrap();
        assert!(all.rows.iter().all(|r| r.node_id.is_some()));
        let top = audit(
            &s.conn,
            &at(OWNER),
            &AuditQuery {
                action: Some("session.".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(top.rows.len(), 1);
        // Asking for another company's place is refused.
        assert!(audit(
            &s.conn,
            &at(cpa_b),
            &AuditQuery {
                node_id: Some(s.company_a),
                ..Default::default()
            }
        )
        .is_err());
        // Staff have no audit.read.
        assert!(audit(&s.conn, &at(STAFF), &AuditQuery::default()).is_err());
        let _ = CPA;
    }

    #[test]
    fn audit_pages_newest_first() {
        let s = sample();
        for i in 0..5 {
            audit::record(
                &s.conn,
                &at(OWNER),
                &Event::ok("test.page")
                    .node(s.location_1)
                    .record(&format!("x:{i}")),
            )
            .unwrap();
        }
        let q = AuditQuery {
            action: Some("test.page".into()),
            limit: 2,
            ..Default::default()
        };
        let p1 = audit(&s.conn, &at(OWNER), &q).unwrap();
        assert_eq!(
            p1.rows
                .iter()
                .map(|r| r.record.clone().unwrap())
                .collect::<Vec<_>>(),
            ["x:4", "x:3"]
        );
        let p2 = audit(
            &s.conn,
            &at(OWNER),
            &AuditQuery {
                before_id: p1.next,
                ..q.clone()
            },
        )
        .unwrap();
        assert_eq!(p2.rows[0].record.as_deref(), Some("x:2"));
        let p3 = audit(
            &s.conn,
            &at(OWNER),
            &AuditQuery {
                before_id: Some(p2.next.unwrap()),
                limit: 5,
                ..q
            },
        )
        .unwrap();
        assert_eq!(p3.rows.len(), 1);
        assert_eq!(p3.next, None);
        // A literal underscore in the prefix doesn't match any character.
        let none = audit(
            &s.conn,
            &at(OWNER),
            &AuditQuery {
                action: Some("test_".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(none.rows.is_empty());
    }

    #[test]
    fn amounts_parse_as_cents() {
        assert_eq!(cents_of("$1,234.50"), Some(123_450));
        assert_eq!(cents_of("12"), Some(1_200));
        assert_eq!(cents_of(".5"), Some(50));
        assert_eq!(cents_of("rent"), None);
        assert_eq!(cents_of("1.234"), None);
    }

    #[test]
    fn staff_see_only_their_own_records() {
        let s = sample();
        let file = |owner: &str, name: &str| {
            s.conn
                .execute(
                    "INSERT INTO file (owner_principal, node_id, kind, name, mime, size, sha256, status, created_at_ns)
                     VALUES (?1, ?2, 'document', ?3, 'application/pdf', 10, zeroblob(32), 'stored', 0)",
                    rusqlite::params![owner, s.location_1, name],
                )
                .unwrap();
        };
        file(STAFF, "rent-mine.pdf");
        file(OWNER, "rent-lease.pdf");
        let staff = everything(&s.conn, &at(STAFF), "rent").unwrap();
        assert_eq!(
            staff.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
            ["rent-mine.pdf"]
        );
        let owner = everything(&s.conn, &at(OWNER), "rent").unwrap();
        assert_eq!(owner.iter().filter(|h| h.kind == HitKind::File).count(), 2);
        assert!(everything(&s.conn, &at(STAFF), "r").is_err());
    }
}
