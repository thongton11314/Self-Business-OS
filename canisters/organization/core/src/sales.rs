//! Point-of-sale connections and daily sales posting (#90; decision 0014, design
//! doc "Customers and sales, B2C", mockup board 18).
//!
//! Each location has one point of sale, picked by an admin (`sales.connect`):
//! Square, read through its API, or a file import (#91). Square orders arrive
//! through the cursor-based sync (`bos_core::sync`), one replicated call for every
//! connected location. Each sale becomes ledger-ready amounts in `pos_entry`: net
//! sales by business line, sales tax, tips, what was collected by card, cash or
//! other tenders, card fees and refunds. A later change to a sale (a late refund,
//! a fee Square adds afterwards) adds only the difference, so nothing is counted
//! twice and posted amounts never change.
//!
//! After a location's day closes (4 AM the next morning, local time) the system
//! posts that day once: one journal per location and day, source `pos_sale`. It is
//! made by the system from a read-only source, so it has no human maker to check;
//! the control is the expected card deposit, matched in the bank inbox (#89).
//! Business OS never takes or moves money.

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::square::{self, Order, TenderKind};
use crate::{audit, customers, localtime, org, sync, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;

/// The sync feed for every Square location.
pub const SQUARE_FEED: &str = "square:orders";
/// A day posts after this local hour on the next day (late closes and tips settle).
pub const POST_AFTER_HOUR: u32 = 4;
/// Most days one posting run handles (the rest go in the next run).
pub const MAX_DAYS_PER_RUN: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Square,
    File,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Provider::Square => "square",
            Provider::File => "file",
        }
    }
    fn from_key(k: &str) -> Self {
        if k == "square" {
            Provider::Square
        } else {
            Provider::File
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosConnection {
    pub unit_id: i64,
    pub unit_name: String,
    pub provider: Provider,
    pub square_location_id: Option<String>,
    pub default_business_line_id: Option<i64>,
    /// The last day posted, if any.
    pub last_posted_day: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionInput {
    pub unit_id: i64,
    pub provider: Provider,
    pub square_location_id: Option<String>,
    pub default_business_line_id: Option<i64>,
}

/// A menu item and its business line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub item_key: String,
    pub name: String,
    pub business_line_id: Option<i64>,
}

/// One amount, ready for the books. Buckets are fixed names (see migration 15).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    bucket: &'static str,
    line: Option<i64>,
    day: String,
}

fn unit_info(conn: &Connection, unit: i64) -> CoreResult<(i64, String, String)> {
    let row: Option<(Option<i64>, String, String, String, String)> = conn
        .query_row(
            "SELECT legal_entity_id, kind, status, time_zone, name FROM node WHERE id = ?1",
            [unit],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    match row {
        Some((Some(e), kind, status, tz, name))
            if kind != "legal_entity" && kind != "organization" && status == "active" =>
        {
            Ok((e, tz, name))
        }
        _ => Err(CoreError::Invalid(
            "pick an active location or office".into(),
        )),
    }
}

/// True if the caller may read sales at `unit`: at the place itself, its company
/// or the organization.
fn can_read(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    if access::allows(conn, ctx, cap::SALES_READ, unit) {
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
        if access::allows(conn, ctx, cap::SALES_READ, e) {
            return Ok(true);
        }
    }
    Ok(org::root(conn)?.is_some_and(|r| access::allows(conn, ctx, cap::SALES_READ, r)))
}

fn require_read(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<()> {
    if can_read(conn, ctx, unit)? {
        Ok(())
    } else {
        Err(CoreError::Denied(format!("sales.read at node {unit}")))
    }
}

fn check_line(conn: &Connection, line: Option<i64>) -> CoreResult<()> {
    if let Some(l) = line {
        let ok: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM business_line WHERE id = ?1 AND archived = 0)",
            [l],
            |r| r.get(0),
        )?;
        if !ok {
            return Err(CoreError::Invalid("pick an active business line".into()));
        }
    }
    Ok(())
}

// ---- connections ----

/// Point-of-sale connections the caller may see (connect or read sales there).
pub fn list_connections(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<PosConnection>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.unit_id, n.name, c.provider, c.square_location_id, c.default_business_line_id,
                (SELECT MAX(business_day) FROM pos_day d WHERE d.unit_id = c.unit_id)
         FROM pos_connection c JOIN node n ON n.id = c.unit_id ORDER BY lower(n.name)",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(PosConnection {
                unit_id: r.get(0)?,
                unit_name: r.get(1)?,
                provider: Provider::from_key(&r.get::<_, String>(2)?),
                square_location_id: r.get(3)?,
                default_business_line_id: r.get(4)?,
                last_posted_day: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for c in rows {
        if access::allows(conn, ctx, cap::SALES_CONNECT, c.unit_id)
            || can_read(conn, ctx, c.unit_id)?
        {
            out.push(c);
        }
    }
    Ok(out)
}

/// Picks a location's point of sale (replacing the earlier choice).
pub fn save_connection(conn: &Connection, ctx: &Ctx, c: &ConnectionInput) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::SALES_CONNECT, c.unit_id)?;
    unit_info(conn, c.unit_id)?;
    check_line(conn, c.default_business_line_id)?;
    let square_id = match (c.provider, c.square_location_id.as_deref().map(str::trim)) {
        (Provider::Square, Some(id))
            if !id.is_empty()
                && id.len() <= 64
                && id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') =>
        {
            Some(id.to_string())
        }
        (Provider::Square, _) => {
            return Err(CoreError::Invalid(
                "pick the Square location to read".into(),
            ))
        }
        (Provider::File, _) => None,
    };
    if let Some(id) = &square_id {
        let other: Option<i64> = conn
            .query_row(
                "SELECT unit_id FROM pos_connection WHERE square_location_id = ?1 AND unit_id != ?2",
                (id, c.unit_id),
                |r| r.get(0),
            )
            .optional()?;
        if other.is_some() {
            return Err(CoreError::Invalid(
                "that Square location is already connected to another place".into(),
            ));
        }
    }
    conn.execute(
        "INSERT INTO pos_connection (unit_id, provider, square_location_id, default_business_line_id,
             updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (unit_id) DO UPDATE SET provider = ?2, square_location_id = ?3,
             default_business_line_id = ?4, updated_by = ?5, updated_at_ns = ?6",
        rusqlite::params![
            c.unit_id,
            c.provider.key(),
            square_id,
            c.default_business_line_id,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.save_connection")
            .node(c.unit_id)
            .record(&format!("pos_connection:{}", c.unit_id))
            .after(
                format!(
                    "{}|{square_id:?}|{:?}",
                    c.provider.key(),
                    c.default_business_line_id
                )
                .as_bytes(),
            ),
    )?;
    Ok(())
}

/// Stops reading a location's point of sale. Stored sales stay.
pub fn remove_connection(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::SALES_CONNECT, unit)?;
    let n = conn.execute("DELETE FROM pos_connection WHERE unit_id = ?1", [unit])?;
    if n == 0 {
        return Err(CoreError::NotFound(
            "that place has no point of sale".into(),
        ));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.remove_connection")
            .node(unit)
            .record(&format!("pos_connection:{unit}")),
    )?;
    Ok(())
}

/// The Square locations to read, in groups Square accepts in one search (no access
/// check: for the timer).
pub fn square_location_ids(conn: &Connection) -> CoreResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.square_location_id FROM pos_connection c JOIN node n ON n.id = c.unit_id
         WHERE c.provider = 'square' AND n.status = 'active' ORDER BY c.unit_id",
    )?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(ids.into_iter().take(square::MAX_LOCATIONS).collect())
}

/// The Square token the timer uses and whether it is the sandbox: the live
/// connection when there is one, else the sandbox. `None` when neither is
/// connected (or still waiting).
pub fn square_token(conn: &Connection, now_ns: u64) -> CoreResult<Option<(String, bool)>> {
    use crate::integrations::{secret_for, SQUARE, SQUARE_SANDBOX};
    if let Some((key, _)) = secret_for(conn, now_ns, SQUARE.key)? {
        return Ok(Some((key, false)));
    }
    Ok(secret_for(conn, now_ns, SQUARE_SANDBOX.key)?.map(|(key, _)| (key, true)))
}

/// Checks the caller may pick points of sale somewhere (before listing Square locations).
pub fn require_connect_anywhere(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let mut stmt = conn.prepare_cached("SELECT id FROM node WHERE status = 'active'")?;
    let nodes = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    if std::iter::once(root)
        .chain(nodes)
        .any(|n| access::allows(conn, ctx, cap::SALES_CONNECT, n))
    {
        Ok(())
    } else {
        Err(CoreError::Denied("sales.connect".into()))
    }
}

// ---- items ----

/// Menu items seen so far, untagged first. Point-of-sale managers only.
pub fn list_items(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Item>> {
    require_connect_anywhere(conn, ctx)?;
    let mut stmt = conn.prepare_cached(
        "SELECT item_key, name, business_line_id FROM pos_item
         ORDER BY business_line_id IS NOT NULL, lower(name) LIMIT 1000",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Item {
            item_key: r.get(0)?,
            name: r.get(1)?,
            business_line_id: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Tags a menu item with a business line; sales from now on carry it.
pub fn set_item_line(
    conn: &Connection,
    ctx: &Ctx,
    item_key: &str,
    line: Option<i64>,
) -> CoreResult<()> {
    require_connect_anywhere(conn, ctx)?;
    check_line(conn, line)?;
    let n = conn.execute(
        "UPDATE pos_item SET business_line_id = ?2 WHERE item_key = ?1",
        rusqlite::params![item_key, line],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound("that menu item".into()));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.set_item_line")
            .record(&format!("pos_item:{item_key}"))
            .after(format!("{line:?}").as_bytes()),
    )?;
    Ok(())
}

// ---- recording sales ----

/// Splits `total` across weights in proportion, to the cent, remainder to the largest.
fn split(total: i64, weights: &[(Option<i64>, i64)]) -> Vec<(Option<i64>, i64)> {
    let sum: i64 = weights.iter().map(|w| w.1.max(0)).sum();
    if sum == 0 || weights.is_empty() {
        return vec![(weights.first().and_then(|w| w.0), total)];
    }
    let mut out: Vec<(Option<i64>, i64)> = weights
        .iter()
        .map(|(l, w)| {
            (
                *l,
                ((total as i128 * (*w).max(0) as i128) / sum as i128) as i64,
            )
        })
        .collect();
    let rest = total - out.iter().map(|x| x.1).sum::<i64>();
    if let Some(big) = out.iter_mut().max_by_key(|x| x.1.abs()) {
        big.1 += rest;
    }
    out
}

fn item_line(conn: &Connection, ctx: &Ctx, item_key: &str, name: &str) -> CoreResult<Option<i64>> {
    conn.execute(
        "INSERT OR IGNORE INTO pos_item (item_key, name, first_seen_ns) VALUES (?1, ?2, ?3)",
        (item_key, name, ctx.now_ns as i64),
    )?;
    Ok(conn.query_row(
        "SELECT business_line_id FROM pos_item WHERE item_key = ?1",
        [item_key],
        |r| r.get(0),
    )?)
}

/// What a Square order should add up to in the books, by bucket, line and day.
fn target(
    conn: &Connection,
    ctx: &Ctx,
    o: &Order,
    tz: &str,
    default_line: Option<i64>,
) -> CoreResult<BTreeMap<Key, i64>> {
    let day = localtime::local_date(o.closed_at_ns, tz);
    let mut t: BTreeMap<Key, i64> = BTreeMap::new();
    let mut add = |bucket: &'static str, line: Option<i64>, day: &str, v: i64| {
        if v != 0 {
            *t.entry(Key {
                bucket,
                line,
                day: day.to_string(),
            })
            .or_default() += v;
        }
    };
    let mut collected = 0i64;
    for tender in &o.tenders {
        let bucket = match tender.kind {
            TenderKind::Card => "card",
            TenderKind::Cash => "cash",
            TenderKind::Other => "other",
        };
        add(bucket, None, &day, tender.amount_cents);
        add("fees", None, &day, tender.fee_cents);
        collected += tender.amount_cents;
    }
    add("tax", None, &day, o.tax_cents);
    add("tips", None, &day, o.tip_cents);
    // Net sales are what was collected less tax and tips, so every sale balances.
    let sales = collected - o.tax_cents - o.tip_cents;
    let mut weights: Vec<(Option<i64>, i64)> = Vec::new();
    for l in &o.lines {
        let line = item_line(conn, ctx, &l.item_key, &l.name)?.or(default_line);
        match weights.iter_mut().find(|w| w.0 == line) {
            Some(w) => w.1 += l.net_cents,
            None => weights.push((line, l.net_cents)),
        }
    }
    if weights.is_empty() {
        weights.push((default_line, 1));
    }
    for (line, v) in split(sales, &weights) {
        add("sales", line, &day, v);
    }
    for r in &o.refunds {
        let kind = o
            .tenders
            .iter()
            .find(|t| t.id == r.tender_id)
            .map(|t| t.kind)
            .unwrap_or(TenderKind::Card);
        let bucket = match kind {
            TenderKind::Card => "refunds_card",
            TenderKind::Cash => "refunds_cash",
            TenderKind::Other => "refunds_other",
        };
        add(
            bucket,
            None,
            &localtime::local_date(r.created_at_ns, tz),
            r.amount_cents,
        );
    }
    Ok(t)
}

fn day_posted(conn: &Connection, unit: i64, day: &str) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pos_day WHERE unit_id = ?1 AND business_day = ?2)",
        (unit, day),
        |r| r.get(0),
    )?)
}

fn bucket_name(b: &str) -> &'static str {
    [
        "sales",
        "tax",
        "tips",
        "card",
        "cash",
        "other",
        "fees",
        "refunds_card",
        "refunds_cash",
        "refunds_other",
    ]
    .into_iter()
    .find(|x| *x == b)
    .unwrap_or("sales")
}

/// Brings one sale's stored amounts to `target`, adding only differences. A
/// difference for a day already posted goes with `today`.
pub(crate) fn record_amounts(
    conn: &Connection,
    ctx: &Ctx,
    unit: i64,
    external_id: &str,
    target: &BTreeMap<(&'static str, Option<i64>, String), i64>,
    today: &str,
) -> CoreResult<()> {
    let mut have: BTreeMap<(&'static str, Option<i64>, String), i64> = BTreeMap::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT bucket, business_line_id, for_day, SUM(amount_cents) FROM pos_entry
             WHERE unit_id = ?1 AND external_id = ?2 GROUP BY bucket, business_line_id, for_day",
        )?;
        let rows = stmt.query_map((unit, external_id), |r| {
            Ok((
                bucket_name(&r.get::<_, String>(0)?),
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (b, l, d, v) = row?;
            have.insert((b, l, d), v);
        }
    }
    let keys: std::collections::BTreeSet<_> = have.keys().chain(target.keys()).cloned().collect();
    for k in keys {
        let diff = target.get(&k).copied().unwrap_or(0) - have.get(&k).copied().unwrap_or(0);
        if diff == 0 {
            continue;
        }
        let business_day = if day_posted(conn, unit, &k.2)? {
            today.to_string()
        } else {
            k.2.clone()
        };
        conn.execute(
            "INSERT INTO pos_entry (unit_id, external_id, bucket, business_line_id, for_day,
                 business_day, amount_cents, created_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                unit,
                external_id,
                k.0,
                k.1,
                k.2,
                business_day,
                diff,
                ctx.now_ns as i64
            ],
        )?;
    }
    Ok(())
}

/// Stores one Square order (new or changed). Orders from a Square location that
/// isn't connected are skipped.
pub fn record_square_order(conn: &Connection, ctx: &Ctx, o: &Order) -> CoreResult<()> {
    let row: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT unit_id, default_business_line_id FROM pos_connection
             WHERE provider = 'square' AND square_location_id = ?1",
            [&o.location_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((unit, default_line)) = row else {
        return Ok(());
    };
    record_order(conn, ctx, unit, default_line, o).map(|_| ())
}

/// Stores one sale at a place and adds its amounts (or the difference from what
/// was stored before). Returns true when the sale is new.
fn record_order(
    conn: &Connection,
    ctx: &Ctx,
    unit: i64,
    default_line: Option<i64>,
    o: &Order,
) -> CoreResult<bool> {
    let tz: String = conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [unit], |r| {
        r.get(0)
    })?;
    let day = localtime::local_date(o.closed_at_ns, &tz);
    let total: i64 = o.tenders.iter().map(|t| t.amount_cents).sum();
    let existed: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pos_order WHERE unit_id = ?1 AND external_id = ?2)",
        (unit, &o.id),
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO pos_order (unit_id, external_id, business_day, customer_ref, total_cents)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (unit_id, external_id) DO UPDATE SET customer_ref = ?4, total_cents = ?5",
        rusqlite::params![unit, &o.id, day, o.customer_id, total],
    )?;
    let t = target(conn, ctx, o, &tz, default_line)?
        .into_iter()
        .map(|(k, v)| ((k.bucket, k.line, k.day), v))
        .collect();
    record_amounts(
        conn,
        ctx,
        unit,
        &o.id,
        &t,
        &localtime::local_date(ctx.now_ns, &tz),
    )?;
    Ok(!existed)
}

// ---- point-of-sale file import (#91) ----

/// Most rows one import call takes.
pub const MAX_FILE_ROWS: usize = 2000;
/// Largest saved mapping (JSON from the browser).
const MAX_MAPPING_BYTES: usize = 4096;

/// One line of a point-of-sale file after the browser applied the mapping. A
/// sale can span several lines (one per item); lines of a sale share `sale_id`,
/// and its day, tender and amounts add up across them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub sale_id: String,
    /// Local date at the location, YYYY-MM-DD.
    pub day: String,
    pub item: String,
    /// The line's sale before tax.
    pub net_cents: i64,
    pub tax_cents: i64,
    pub tip_cents: i64,
    pub tender: TenderKind,
    pub fee_cents: i64,
    /// Refunded on the same day.
    pub refund_cents: i64,
    /// The customer on the sale, when the file has them (#675): the file's own
    /// customer id, the name, email and phone. Lines of one sale name the same
    /// customer; the first line that names one counts.
    pub customer: Option<FileCustomer>,
}

/// A customer named on a file line (#675).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileCustomer {
    pub reference: Option<String>,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// What one import call did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileResult {
    pub sales_new: u32,
    pub sales_seen: u32,
    /// Customers named in the file and matched to an existing record (#675).
    pub customers_matched: u32,
    /// Customers named in the file and added.
    pub customers_added: u32,
}

/// Holds `c` at the place, its company or the organization.
fn allowed_here(conn: &Connection, ctx: &Ctx, c: access::Cap, unit: i64) -> CoreResult<bool> {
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

fn require_import(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<Option<i64>> {
    if !allowed_here(conn, ctx, cap::SALES_IMPORT, unit)? {
        return Err(CoreError::Denied(format!("sales.import at node {unit}")));
    }
    let row: Option<(String, Option<i64>)> = conn
        .query_row(
            "SELECT provider, default_business_line_id FROM pos_connection WHERE unit_id = ?1",
            [unit],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((p, line)) if p == "file" => Ok(line),
        Some(_) => Err(CoreError::Invalid(
            "this place reads its sales from Square; files are for other points of sale".into(),
        )),
        None => Err(CoreError::Invalid(
            "an admin first sets this place's point of sale to File import".into(),
        )),
    }
}

/// Saves the column mapping for a place's files (JSON from the browser).
pub fn save_file_mapping(conn: &Connection, ctx: &Ctx, unit: i64, mapping: &str) -> CoreResult<()> {
    require_import(conn, ctx, unit)?;
    if mapping.len() > MAX_MAPPING_BYTES {
        return Err(CoreError::Invalid("the mapping is too large".into()));
    }
    conn.execute(
        "UPDATE pos_connection SET file_mapping = ?2 WHERE unit_id = ?1",
        (unit, mapping),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.save_file_mapping")
            .node(unit)
            .after(mapping.as_bytes()),
    )?;
    Ok(())
}

/// The saved mapping for a place's files, if any (anyone who may import there).
pub fn file_mapping(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<Option<String>> {
    require_import(conn, ctx, unit)?;
    Ok(conn.query_row(
        "SELECT file_mapping FROM pos_connection WHERE unit_id = ?1",
        [unit],
        |r| r.get(0),
    )?)
}

/// Imports file lines for a place: each sale is stored once (by its id in the
/// file) and adds its amounts, or the difference if it was imported before, so
/// the same file twice adds nothing. Days post like Square days. A bad line
/// rolls the call back and names the line.
pub fn import_file_rows(
    conn: &Connection,
    ctx: &Ctx,
    unit: i64,
    rows: &[FileRow],
) -> CoreResult<FileResult> {
    let default_line = require_import(conn, ctx, unit)?;
    if rows.len() > MAX_FILE_ROWS {
        return Err(CoreError::Invalid(format!(
            "send at most {MAX_FILE_ROWS} lines at a time"
        )));
    }
    let tz: String = conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [unit], |r| {
        r.get(0)
    })?;
    let today = localtime::local_date(ctx.now_ns, &tz);
    let mut sales: BTreeMap<String, Order> = BTreeMap::new();
    // Customers named in the file, by their point-of-sale reference.
    let mut people: BTreeMap<String, customers::PosCustomer> = BTreeMap::new();
    let key = if rows.iter().any(|r| r.customer.is_some()) {
        Some(customers::index_key(conn)?.ok_or_else(|| {
            CoreError::Invalid(
                "customer matching is not ready yet; try the file again in a few minutes".into(),
            )
        })?)
    } else {
        None
    };
    for (i, r) in rows.iter().enumerate() {
        let line = |m: &str| CoreError::Invalid(format!("line {}: {m}", i + 1));
        let id = r.sale_id.trim();
        if id.is_empty() || id.len() > 64 {
            return Err(line("each sale needs an id of up to 64 characters"));
        }
        let closed = localtime::local_noon_ns(&r.day, &tz)
            .ok_or_else(|| line("the date isn't a real date"))?;
        if r.day > today {
            return Err(line("the date is in the future"));
        }
        if [
            r.net_cents,
            r.tax_cents,
            r.tip_cents,
            r.fee_cents,
            r.refund_cents,
        ]
        .iter()
        .any(|v| v.unsigned_abs() > 100_000_000)
        {
            return Err(line("an amount is too large"));
        }
        if r.net_cents < 0
            || r.tax_cents < 0
            || r.tip_cents < 0
            || r.fee_cents < 0
            || r.refund_cents < 0
        {
            return Err(line(
                "amounts are positive; refunds go in the refund column",
            ));
        }
        let o = sales.entry(id.to_string()).or_insert_with(|| Order {
            id: format!("file:{id}"),
            location_id: String::new(),
            closed_at_ns: closed,
            updated_at: String::new(),
            customer_id: None,
            tax_cents: 0,
            tip_cents: 0,
            lines: vec![],
            tenders: vec![square::Tender {
                id: "T".into(),
                kind: r.tender,
                amount_cents: 0,
                fee_cents: 0,
            }],
            refunds: vec![],
        });
        if o.closed_at_ns != closed {
            return Err(line("lines of one sale have different dates"));
        }
        if let (Some(c), Some(key), None) = (&r.customer, &key, &o.customer_id) {
            if c.reference.as_deref().is_some_and(|x| x.trim().len() > 64)
                || c.name.len() > 200
                || c.email.as_deref().is_some_and(|x| x.len() > 254)
                || c.phone.as_deref().is_some_and(|x| x.len() > 40)
            {
                return Err(line("a customer detail is too long"));
            }
            let mut words = c.name.split_whitespace();
            let first = words.next().unwrap_or("").to_string();
            let last = words.collect::<Vec<_>>().join(" ");
            if let Some(cref) = customers::file_customer_ref(
                key,
                c.reference.as_deref(),
                &first,
                c.email.as_deref(),
                c.phone.as_deref(),
            ) {
                people
                    .entry(cref.clone())
                    .or_insert(customers::PosCustomer {
                        customer_ref: cref.clone(),
                        given_name: first,
                        family_name: last,
                        phone: c.phone.clone(),
                        email: c.email.clone(),
                    });
                o.customer_id = Some(cref);
            }
        }
        o.tax_cents += r.tax_cents;
        o.tip_cents += r.tip_cents;
        o.tenders[0].amount_cents += r.net_cents + r.tax_cents + r.tip_cents;
        o.tenders[0].fee_cents += r.fee_cents;
        let name: String = r.item.trim().chars().take(120).collect();
        o.lines.push(square::Line {
            item_key: format!("file:{}", name.to_lowercase()),
            name,
            net_cents: r.net_cents,
        });
        if r.refund_cents > 0 {
            o.refunds.push(square::Refund {
                tender_id: "T".into(),
                amount_cents: r.refund_cents,
                created_at_ns: closed,
            });
        }
    }
    let mut out = FileResult::default();
    for o in sales.values() {
        out.sales_seen += 1;
        out.sales_new += u32::from(record_order(conn, ctx, unit, default_line, o)?);
    }
    if !people.is_empty() {
        let found: Vec<customers::PosCustomer> = people.into_values().collect();
        let (matched, added) = customers::link_customers(conn, ctx, &found)?;
        out.customers_matched = matched;
        out.customers_added = added;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.import_file")
            .node(unit)
            .after(format!("seen={} new={}", out.sales_seen, out.sales_new).as_bytes()),
    )?;
    Ok(out)
}

/// Stores a fetched page of Square orders and moves the feed's cursor, all or
/// nothing (see `sync::apply`).
pub fn apply_square_page(
    conn: &Connection,
    ctx: &Ctx,
    lease: &sync::Lease,
    orders: &[Order],
    next_cursor: Option<String>,
) -> CoreResult<sync::Applied> {
    let page = sync::Page {
        items: orders
            .iter()
            .map(|o| sync::Item {
                external_id: o.id.clone(),
                content: serde_json::to_vec(o).unwrap_or_default(),
            })
            .collect(),
        next_cursor,
    };
    sync::apply(conn, ctx, lease, &page, |c, item, _| {
        let o: Order = serde_json::from_slice(&item.content)
            .map_err(|_| CoreError::Invalid("unreadable order".into()))?;
        record_square_order(c, ctx, &o)
    })
}

// ---- posting days ----

/// Account codes each bucket posts to (US template, `chart.rs`), and whether the
/// bucket's amount is a debit. Card fees and refunds post two lines each.
fn postings(bucket: &str) -> &'static [(&'static str, bool)] {
    match bucket {
        "sales" => &[("4000", false)],
        "tax" => &[("2200", false)],
        "tips" => &[("2310", false)],
        "card" => &[("1090", true)],
        "cash" => &[("1050", true)],
        "other" => &[("2400", true)],
        "fees" => &[("5200", true), ("1090", false)],
        "refunds_card" => &[("4800", true), ("1090", false)],
        "refunds_cash" => &[("4800", true), ("1050", false)],
        "refunds_other" => &[("4800", true), ("2400", false)],
        _ => &[],
    }
}

/// A location's days with amounts waiting, oldest first, that have closed.
fn closed_days(conn: &Connection, now_ns: u64) -> CoreResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT e.unit_id, e.business_day, n.time_zone FROM pos_entry e
         JOIN node n ON n.id = e.unit_id
         WHERE e.posted = 0 ORDER BY e.business_day, e.unit_id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter(|(_, day, tz)| {
            let today = localtime::local_date(now_ns, tz);
            match localtime::add_days(day, 1) {
                Some(next) if next < today => true,
                Some(next) if next == today => localtime::local_hour(now_ns, tz) >= POST_AFTER_HOUR,
                _ => false,
            }
        })
        .map(|(u, d, _)| (u, d))
        .take(MAX_DAYS_PER_RUN)
        .collect())
}

/// The date a sales day books on: the day itself, or the first day of the
/// first month after it that is still open when its month is closed (#95).
fn first_open_date(conn: &Connection, entity: i64, day: &str, now_ns: u64) -> CoreResult<String> {
    let mut period = ledger::period_of(day)?;
    for step in 0..24 {
        if crate::period::status_at(conn, entity, period, now_ns)? == crate::period::Status::Open {
            return Ok(if step == 0 {
                day.to_string()
            } else {
                format!("{}-{:02}-01", period / 100, period % 100)
            });
        }
        period = if period % 100 == 12 {
            (period / 100 + 1) * 100 + 1
        } else {
            period + 1
        };
    }
    Err(CoreError::Invalid(format!(
        "no open month after {day} to book its sales in"
    )))
}

/// Posts one location's closed day: one journal from the system, source
/// `pos_sale`. Returns the journal id, or `None` when the day's amounts cancel out.
pub fn post_day(conn: &Connection, ctx: &Ctx, unit: i64, day: &str) -> CoreResult<Option<i64>> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system posts sales days".into()));
    }
    let (entity, _, name) = unit_info(conn, unit)?;
    let mut sums: BTreeMap<(String, Option<i64>), i64> = BTreeMap::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT bucket, business_line_id, SUM(amount_cents) FROM pos_entry
             WHERE unit_id = ?1 AND business_day = ?2 AND posted = 0
             GROUP BY bucket, business_line_id",
        )?;
        let rows = stmt.query_map((unit, day), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for row in rows {
            let (b, l, v): (String, Option<i64>, i64) = row?;
            sums.insert((b, l), v);
        }
    }
    let mut lines: BTreeMap<(i64, Option<i64>), i64> = BTreeMap::new(); // signed: debit positive
    let mut deposit = 0i64;
    for ((bucket, line), v) in &sums {
        for (code, debit) in postings(bucket) {
            let account = ledger::account_id_by_code(conn, entity, code)?;
            let tag = if *code == "4000" { *line } else { None };
            *lines.entry((account, tag)).or_default() += if *debit { *v } else { -*v };
        }
        deposit += match bucket.as_str() {
            "card" => *v,
            "fees" | "refunds_card" => -*v,
            _ => 0,
        };
    }
    let journal_lines: Vec<LineInput> = lines
        .into_iter()
        .filter(|(_, v)| *v != 0)
        .map(|((account, tag), v)| LineInput {
            account_id: account,
            unit_id: unit,
            debit_cents: v.max(0),
            credit_cents: (-v).max(0),
            memo: String::new(),
            business_line_id: tag,
            program_id: None,
        })
        .collect();
    let entry_date = first_open_date(conn, entity, day, ctx.now_ns)?;
    let journal = if journal_lines.len() >= 2 {
        let memo = if entry_date == day {
            format!("Point-of-sale sales, {name}, {day}")
        } else {
            format!("Point-of-sale sales, {name}, {day} (month closed, booked {entry_date})")
        };
        let j = JournalInput {
            legal_entity_id: entity,
            entry_date: entry_date.clone(),
            memo,
            lines: journal_lines,
            submit: true,
        };
        Some(ledger::post_system_journal(conn, ctx, &j, "pos_sale")?)
    } else {
        None
    };
    // Amounts that cancel out post no journal but are still marked as handled.
    conn.execute(
        "UPDATE pos_entry SET posted = 1, journal_id = ?3
         WHERE unit_id = ?1 AND business_day = ?2 AND posted = 0",
        rusqlite::params![unit, day, journal],
    )?;
    conn.execute(
        "INSERT INTO pos_day (unit_id, business_day, journal_id, entry_date, expected_deposit_cents,
             posted_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![unit, day, journal, entry_date, deposit, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("sales.post_day")
            .node(unit)
            .record(&format!("pos_day:{unit}:{day}"))
            .after(format!("journal:{journal:?};deposit:{deposit}").as_bytes()),
    )?;
    Ok(journal)
}

/// Posts every closed day that has amounts waiting. A day that can't post (for
/// example an account archived in the chart) is skipped and reported; the others
/// still post. Returns (posted, problems).
pub fn post_closed_days(conn: &Connection, ctx: &Ctx) -> CoreResult<(u32, Vec<String>)> {
    let mut posted = 0;
    let mut problems = Vec::new();
    for (unit, day) in closed_days(conn, ctx.now_ns)? {
        let sp = conn.unchecked_transaction()?;
        match post_day(&sp, ctx, unit, &day) {
            Ok(journal) => {
                sp.commit()?;
                posted += u32::from(journal.is_some());
            }
            Err(e) => {
                drop(sp);
                problems.push(format!("{day} at place {unit}: {e}"));
            }
        }
    }
    Ok((posted, problems))
}

// ---- the sales screen ----

/// One location's day, for the sales screen (mockup board 18).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaySummary {
    pub unit_id: i64,
    pub unit_name: String,
    pub day: String,
    pub sales_cents: i64,
    pub tax_cents: i64,
    pub tips_cents: i64,
    pub card_cents: i64,
    pub cash_cents: i64,
    pub other_cents: i64,
    pub fees_cents: i64,
    pub refunds_cents: i64,
    pub refund_count: u32,
    pub visits: u32,
    pub new_customers: u32,
    /// Net sales by business line (`None`: untagged).
    pub by_line: Vec<(Option<i64>, i64)>,
    /// Card collected less fees and card refunds: what Square should deposit.
    pub expected_deposit_cents: i64,
    pub journal_id: Option<i64>,
}

/// Sales for `day` at every location the caller may read, or one location.
pub fn day_summaries(
    conn: &Connection,
    ctx: &Ctx,
    day: &str,
    unit: Option<i64>,
) -> CoreResult<Vec<DaySummary>> {
    range_summaries(conn, ctx, day, day, unit)
}

/// The longest range `range_summaries` adds up, so a reply stays small and
/// within the query instruction budget (a quarter, for This month and its
/// comparison).
pub const MAX_RANGE_DAYS: i64 = 92;

/// One place's amounts for a period, by bucket and business line. It searches
/// the `pos_entry_for_day` index, so a day reads only that day (#763).
const RANGE_TOTALS_SQL: &str = "SELECT bucket, business_line_id, SUM(amount_cents) FROM pos_entry
     WHERE unit_id = ?1 AND for_day BETWEEN ?2 AND ?3 GROUP BY bucket, business_line_id";

/// Sales from `from` to `to` (both included, YYYY-MM-DD) at every location
/// the caller may read, or one location: each place's days added up, for the
/// simpler Sales screen's week and month (decision 0070, #540). `day` is
/// `from`; `journal_id` is only set for a single day.
pub fn range_summaries(
    conn: &Connection,
    ctx: &Ctx,
    from: &str,
    to: &str,
    unit: Option<i64>,
) -> CoreResult<Vec<DaySummary>> {
    ledger::period_of(from)?;
    ledger::period_of(to)?;
    let span = match (
        crate::localtime::day_number(from),
        crate::localtime::day_number(to),
    ) {
        (Some(a), Some(b)) => b - a + 1,
        _ => return Err(CoreError::Invalid("dates are YYYY-MM-DD".into())),
    };
    if span < 1 {
        return Err(CoreError::Invalid("the range ends before it starts".into()));
    }
    if span > MAX_RANGE_DAYS {
        return Err(CoreError::Invalid(format!(
            "a range is at most {MAX_RANGE_DAYS} days"
        )));
    }
    let single = from == to;
    if let Some(u) = unit {
        require_read(conn, ctx, u)?;
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, name FROM node WHERE kind NOT IN ('organization', 'legal_entity')
           AND (?1 IS NULL OR id = ?1)
           AND (id IN (SELECT unit_id FROM pos_connection)
                OR EXISTS (SELECT 1 FROM pos_order o WHERE o.unit_id = node.id AND o.business_day BETWEEN ?2 AND ?3))
         ORDER BY lower(name)",
    )?;
    let units = stmt
        .query_map(rusqlite::params![unit, from, to], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (u, name) in units {
        if !can_read(conn, ctx, u)? {
            continue;
        }
        let mut s = DaySummary {
            unit_id: u,
            unit_name: name,
            day: from.into(),
            ..Default::default()
        };
        let mut stmt = conn.prepare_cached(RANGE_TOTALS_SQL)?;
        let rows = stmt.query_map((u, from, to), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut refunds_card = 0;
        for row in rows {
            let (b, line, v) = row?;
            if b == "refunds_card" {
                refunds_card += v;
            }
            match b.as_str() {
                "sales" => {
                    s.sales_cents += v;
                    s.by_line.push((line, v));
                }
                "tax" => s.tax_cents += v,
                "tips" => s.tips_cents += v,
                "card" => s.card_cents += v,
                "cash" => s.cash_cents += v,
                "other" => s.other_cents += v,
                "fees" => s.fees_cents += v,
                _ => s.refunds_cents += v,
            }
        }
        s.refund_count = conn.query_row(
            "SELECT COUNT(DISTINCT external_id) FROM pos_entry
             WHERE unit_id = ?1 AND for_day BETWEEN ?2 AND ?3 AND bucket LIKE 'refunds_%' AND amount_cents > 0",
            (u, from, to),
            |r| r.get(0),
        )?;
        let (visits, new): (u32, u32) = conn.query_row(
            "SELECT COUNT(*),
                    COUNT(DISTINCT CASE WHEN customer_ref IS NOT NULL AND NOT EXISTS (
                        SELECT 1 FROM pos_order p2 WHERE p2.customer_ref = o.customer_ref
                          AND p2.business_day < o.business_day) THEN customer_ref END)
             FROM pos_order o WHERE unit_id = ?1 AND business_day BETWEEN ?2 AND ?3",
            (u, from, to),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        s.visits = visits;
        s.new_customers = new;
        s.expected_deposit_cents = s.card_cents - s.fees_cents - refunds_card;
        if single {
            s.journal_id = conn
                .query_row(
                    "SELECT journal_id FROM pos_day WHERE unit_id = ?1 AND business_day = ?2",
                    (u, from),
                    |r| r.get::<_, Option<i64>>(0),
                )
                .optional()?
                .flatten();
        }
        out.push(s);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{
        ctx, sample, Sample, ACCOUNTANT, ADMIN, CONTROLLER, MANAGER, NOW, OWNER, STAFF,
    };
    use crate::square::fixtures::SEARCH;

    fn connect(s: &Sample) {
        save_connection(
            &s.conn,
            &ctx(ADMIN),
            &ConnectionInput {
                unit_id: s.location_1,
                provider: Provider::Square,
                square_location_id: Some("SQ-L1".into()),
                default_business_line_id: None,
            },
        )
        .unwrap();
    }

    /// #763: a day's or month's totals read only that period's amounts, not
    /// every amount the place ever had.
    #[test]
    fn range_totals_read_only_the_period() {
        let conn = crate::test_db();
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {RANGE_TOTALS_SQL}"))
            .unwrap()
            .query_map((1, "2026-12-01", "2026-12-31"), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plan.iter().any(|p| p.contains("pos_entry_for_day")),
            "should search by place and day: {plan:?}"
        );
    }

    fn at(t: &str) -> u64 {
        localtime::parse_rfc3339(t).unwrap()
    }

    fn sys(t: &str) -> Ctx {
        Ctx::system(at(t))
    }

    /// One timer run: take the lease, "fetch" the fixture, apply it.
    fn sync_fixture(s: &mut Sample, when: &str) -> sync::Applied {
        let (orders, cursor) = square::parse_search(200, SEARCH.as_bytes()).unwrap();
        let lease = sync::begin(&s.conn, &sys(when), SQUARE_FEED)
            .unwrap()
            .unwrap();
        let c = square::Cursor::decode(lease.cursor.as_deref(), at(when));
        let next = c.next(&orders, cursor);
        crate::with_tx(&mut s.conn, |tx| {
            apply_square_page(tx, &sys(when), &lease, &orders, next.clone())
        })
        .unwrap()
    }

    fn balance(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT COALESCE(SUM(b.debit_cents - b.credit_cents), 0) FROM balance b
                 JOIN account a ON a.id = b.account_id WHERE a.legal_entity_id = ?1 AND a.code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn admins_connect_locations_and_others_cannot() {
        let s = sample();
        connect(&s);
        let input = ConnectionInput {
            unit_id: s.location_2,
            provider: Provider::Square,
            square_location_id: Some("SQ-L1".into()),
            default_business_line_id: None,
        };
        assert!(
            save_connection(&s.conn, &ctx(ADMIN), &input).is_err(),
            "one Square location, one place"
        );
        for who in [MANAGER, ACCOUNTANT, STAFF] {
            assert!(matches!(
                save_connection(
                    &s.conn,
                    &ctx(who),
                    &ConnectionInput {
                        square_location_id: Some("SQ-X".into()),
                        ..input.clone()
                    }
                ),
                Err(CoreError::Denied(_))
            ));
        }
        assert_eq!(
            list_connections(&s.conn, &ctx(MANAGER)).unwrap().len(),
            1,
            "a manager sees their place"
        );
        assert!(list_connections(&s.conn, &ctx(STAFF)).unwrap().is_empty());
        assert_eq!(
            square_location_ids(&s.conn).unwrap(),
            vec!["SQ-L1".to_string()]
        );
    }

    /// Acceptance criterion: a closed day posts sales, tips, refunds and fees
    /// once per location; a resync duplicates nothing.
    #[test]
    fn a_closed_day_posts_once_and_a_resync_duplicates_nothing() {
        let mut s = sample();
        connect(&s);
        // Location 1 is in Chicago. ORD-1 (card, 5:05 PM) and ORD-2 (cash, 9:30
        // PM local, after midnight UTC) are both May 1; ORD-3 sold May 1 and was
        // refunded May 3.
        let a = sync_fixture(&mut s, "2026-05-03T20:00:00Z");
        assert_eq!(a.new, 3);
        let day = &day_summaries(&s.conn, &ctx(OWNER), "2026-05-01", None).unwrap()[0];
        assert_eq!(day.visits, 3);
        assert_eq!(day.new_customers, 1);
        assert_eq!(day.sales_cents, 10_000 + 5_000 + 2_000);
        assert_eq!((day.tax_cents, day.tips_cents), (1_360, 1_000));
        assert_eq!(
            (day.card_cents, day.cash_cents, day.fees_cents),
            (13_960, 5_400, 400)
        );
        assert_eq!(day.expected_deposit_cents, 13_960 - 400);

        // Nothing posts before 4 AM on May 2 in Chicago (09:00 UTC).
        let (n, _) = post_closed_days(&s.conn, &sys("2026-05-02T08:59:00Z")).unwrap();
        assert_eq!(n, 0);
        let (n, problems) = post_closed_days(&s.conn, &sys("2026-05-03T20:00:00Z")).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(n, 1, "May 1 posts; May 3 (the refund) hasn't closed");
        assert_eq!(balance(&s, "4000"), -17_000);
        assert_eq!(balance(&s, "2200"), -1_360);
        assert_eq!(balance(&s, "2310"), -1_000);
        assert_eq!(balance(&s, "1050"), 5_400);
        assert_eq!(balance(&s, "5200"), 400);
        assert_eq!(balance(&s, "1090"), 13_960 - 400);
        let j: (String, String, String) = s
            .conn
            .query_row(
                "SELECT status, source, created_by FROM journal WHERE id = (SELECT MIN(journal_id) FROM pos_day)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(j, ("posted".into(), "pos_sale".into(), "system".into()));

        // A resync of the same orders stores and posts nothing more.
        let lease = sync::begin(&s.conn, &sys("2026-05-04T20:00:00Z"), SQUARE_FEED)
            .unwrap()
            .unwrap();
        let (orders, _) = square::parse_search(200, SEARCH.as_bytes()).unwrap();
        let again = crate::with_tx(&mut s.conn, |tx| {
            apply_square_page(tx, &sys("2026-05-04T20:00:00Z"), &lease, &orders, None)
        })
        .unwrap();
        assert_eq!((again.new, again.changed, again.unchanged), (0, 0, 3));
        let (n, _) = post_closed_days(&s.conn, &sys("2026-05-04T20:00:00Z")).unwrap();
        assert_eq!(n, 1, "only May 3, the refund day");
        assert_eq!(balance(&s, "4800"), 2_160);
        assert_eq!(balance(&s, "1090"), 13_960 - 400 - 2_160);
        let (n, _) = post_closed_days(&s.conn, &sys("2026-05-09T20:00:00Z")).unwrap();
        assert_eq!(n, 0, "every day posts once");
        assert_eq!(crate::ledger::imbalance_cents(&s.conn).unwrap(), 0);
    }

    /// Edge case: a day in a month that is already closed books on the first
    /// day of the next open month, with the real day in the memo (#95).
    #[test]
    fn a_day_in_a_closed_month_books_in_the_next_open_month() {
        let mut s = sample();
        connect(&s);
        sync_fixture(&mut s, "2026-05-03T20:00:00Z");
        for (period, status) in [(202605, "hard_closed"), (202606, "soft_closed")] {
            s.conn
                .execute(
                    "INSERT INTO period_close (legal_entity_id, period, status, changed_at_ns)
                     VALUES (?1, ?2, ?3, 1)",
                    rusqlite::params![s.company_a, period, status],
                )
                .unwrap();
        }
        let (n, problems) = post_closed_days(&s.conn, &sys("2026-05-03T20:00:00Z")).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(n, 1);
        let (date, memo): (String, String) = s
            .conn
            .query_row(
                "SELECT j.entry_date, j.memo FROM journal j JOIN pos_day d ON d.journal_id = j.id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(date, "2026-07-01");
        assert!(memo.contains("2026-05-01"), "{memo}");
        let booked: String = s
            .conn
            .query_row("SELECT entry_date FROM pos_day", [], |r| r.get(0))
            .unwrap();
        assert_eq!(booked, "2026-07-01");
    }

    /// Edge case: a late change to a sale in a posted day adds only the difference,
    /// on the day it arrives.
    #[test]
    fn late_fees_on_a_posted_day_post_as_a_difference() {
        let mut s = sample();
        connect(&s);
        sync_fixture(&mut s, "2026-05-02T20:00:00Z");
        post_closed_days(&s.conn, &sys("2026-05-02T20:00:00Z")).unwrap();
        let (mut orders, _) = square::parse_search(200, SEARCH.as_bytes()).unwrap();
        orders.truncate(1);
        orders[0].tenders[0].fee_cents = 350; // Square settled the fee 20 cents higher
        orders[0].updated_at = "2026-05-05T15:00:00Z".into();
        let lease = sync::begin(&s.conn, &sys("2026-05-05T16:00:00Z"), SQUARE_FEED)
            .unwrap()
            .unwrap();
        let a = crate::with_tx(&mut s.conn, |tx| {
            apply_square_page(tx, &sys("2026-05-05T16:00:00Z"), &lease, &orders, None)
        })
        .unwrap();
        assert_eq!(a.changed, 1);
        let diff: (String, i64) = s
            .conn
            .query_row(
                "SELECT business_day, amount_cents FROM pos_entry WHERE posted = 0 AND bucket = 'fees'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(diff, ("2026-05-05".into(), 20));
    }

    #[test]
    fn items_carry_their_business_line() {
        let mut s = sample();
        connect(&s);
        let line = crate::catalogs::save_business_line(
            &s.conn,
            &ctx(OWNER),
            &crate::catalogs::BusinessLine {
                id: None,
                name: "Color services".into(),
                started_on: None,
                manager: None,
                planned: false,
                target_margin_bp: None,
                growth_bp: None,
                plan_margin_bp: None,
                archived: false,
            },
        )
        .unwrap();
        // First sync makes the menu items known.
        sync_fixture(&mut s, "2026-05-02T20:00:00Z");
        set_item_line(&s.conn, &ctx(ADMIN), "ITEM-COLOR", Some(line)).unwrap();
        assert!(matches!(
            set_item_line(&s.conn, &ctx(MANAGER), "ITEM-COLOR", None),
            Err(CoreError::Denied(_))
        ));
        // A new sale of Color is tagged.
        let (mut orders, _) = square::parse_search(200, SEARCH.as_bytes()).unwrap();
        orders.truncate(1);
        orders[0].id = "ORD-9".into();
        let lease = sync::begin(&s.conn, &sys("2026-05-02T21:00:00Z"), SQUARE_FEED)
            .unwrap()
            .unwrap();
        crate::with_tx(&mut s.conn, |tx| {
            apply_square_page(tx, &sys("2026-05-02T21:00:00Z"), &lease, &orders, None)
        })
        .unwrap();
        let tagged: i64 = s
            .conn
            .query_row(
                "SELECT SUM(amount_cents) FROM pos_entry WHERE external_id = 'ORD-9' AND business_line_id = ?1",
                [line],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tagged, 4_000, "Color's share of the $100 sale");
    }

    #[test]
    fn who_reads_sales() {
        let mut s = sample();
        connect(&s);
        sync_fixture(&mut s, "2026-05-02T20:00:00Z");
        for who in [OWNER, ADMIN, ACCOUNTANT, CONTROLLER, MANAGER] {
            assert_eq!(
                day_summaries(&s.conn, &ctx(who), "2026-05-01", None)
                    .unwrap()
                    .len(),
                1,
                "{who}"
            );
        }
        assert!(day_summaries(&s.conn, &ctx(STAFF), "2026-05-01", None)
            .unwrap()
            .is_empty());
        assert!(day_summaries(&s.conn, &ctx(STAFF), "2026-05-01", Some(s.location_1)).is_err());
        assert!(
            post_day(&s.conn, &ctx(OWNER), s.location_1, "2026-05-01").is_err(),
            "people can't post days"
        );
        let _ = NOW;
    }

    #[test]
    fn split_keeps_every_cent() {
        assert_eq!(
            split(1000, &[(Some(1), 1), (Some(2), 2)]),
            vec![(Some(1), 333), (Some(2), 667)]
        );
        assert_eq!(split(-500, &[(None, 0)]), vec![(None, -500)]);
    }

    fn file_row(id: &str, day: &str, item: &str, net: i64, tender: TenderKind) -> FileRow {
        FileRow {
            sale_id: id.into(),
            day: day.into(),
            item: item.into(),
            net_cents: net,
            tax_cents: net / 10,
            tip_cents: 0,
            tender,
            fee_cents: if tender == TenderKind::Card { 30 } else { 0 },
            refund_cents: 0,
            customer: None,
        }
    }

    fn file_place(s: &Sample) {
        save_connection(
            &s.conn,
            &ctx(ADMIN),
            &ConnectionInput {
                unit_id: s.location_1,
                provider: Provider::File,
                square_location_id: None,
                default_business_line_id: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn a_range_adds_up_its_days_and_is_capped() {
        let s = sample();
        file_place(&s);
        let rows = vec![
            file_row("A1", "2026-05-01", "Haircut", 5_000, TenderKind::Card),
            file_row("A2", "2026-05-02", "Trim", 2_000, TenderKind::Cash),
        ];
        let at = sys("2026-05-03T20:00:00Z");
        let mgr = Ctx {
            now_ns: at.now_ns,
            ..ctx(MANAGER)
        };
        import_file_rows(&s.conn, &mgr, s.location_1, &rows).unwrap();
        post_closed_days(&s.conn, &at).unwrap();
        let both =
            &range_summaries(&s.conn, &ctx(OWNER), "2026-05-01", "2026-05-02", None).unwrap()[0];
        assert_eq!(both.day, "2026-05-01");
        assert_eq!(
            (both.sales_cents, both.card_cents, both.cash_cents),
            (7_000, 5_500, 2_200)
        );
        assert_eq!(both.visits, 2);
        assert_eq!(both.journal_id, None, "a range names no single journal");
        let one =
            &range_summaries(&s.conn, &ctx(OWNER), "2026-05-02", "2026-05-02", None).unwrap()[0];
        assert_eq!(
            one,
            &day_summaries(&s.conn, &ctx(OWNER), "2026-05-02", None).unwrap()[0]
        );
        assert!(one.journal_id.is_some());
        // Backwards, too long or not a date: refused.
        assert!(range_summaries(&s.conn, &ctx(OWNER), "2026-05-02", "2026-05-01", None).is_err());
        assert!(range_summaries(&s.conn, &ctx(OWNER), "2026-01-01", "2026-04-03", None).is_err());
        assert!(range_summaries(&s.conn, &ctx(OWNER), "2026-01-01", "2026-04-02", None).is_ok());
        assert!(range_summaries(&s.conn, &ctx(OWNER), "May 1", "2026-05-02", None).is_err());
        // Same guard as a day: someone without the place sees nothing of it.
        assert!(
            range_summaries(&s.conn, &ctx(STAFF), "2026-05-01", "2026-05-02", None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn the_same_file_twice_adds_nothing_and_mixed_days_split() {
        let s = sample();
        file_place(&s);
        let rows = vec![
            file_row("A1", "2026-05-01", "Haircut", 5_000, TenderKind::Card),
            file_row("A1", "2026-05-01", "Color", 3_000, TenderKind::Card),
            file_row("A2", "2026-05-02", "Trim", 2_000, TenderKind::Cash),
        ];
        let at = sys("2026-05-03T20:00:00Z");
        let mgr = Ctx {
            now_ns: at.now_ns,
            ..ctx(MANAGER)
        };
        let r = import_file_rows(&s.conn, &mgr, s.location_1, &rows).unwrap();
        assert_eq!((r.sales_seen, r.sales_new), (2, 2));
        let again = import_file_rows(&s.conn, &mgr, s.location_1, &rows).unwrap();
        assert_eq!((again.sales_seen, again.sales_new), (2, 0));
        let may1 = &day_summaries(&s.conn, &ctx(OWNER), "2026-05-01", None).unwrap()[0];
        assert_eq!(may1.sales_cents, 8_000);
        assert_eq!(may1.tax_cents, 800);
        assert_eq!(may1.card_cents, 8_800);
        assert_eq!(may1.fees_cents, 60);
        assert_eq!(may1.visits, 1);
        let may2 = &day_summaries(&s.conn, &ctx(OWNER), "2026-05-02", None).unwrap()[0];
        assert_eq!((may2.sales_cents, may2.cash_cents), (2_000, 2_200));
        let (n, problems) = post_closed_days(&s.conn, &at).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(n, 2);
        assert_eq!(balance(&s, "4000"), -10_000);
        assert_eq!(crate::ledger::imbalance_cents(&s.conn).unwrap(), 0);
        // A corrected file after posting adds only the difference, on the day it arrives.
        let mut fixed = rows.clone();
        fixed[2].refund_cents = 2_200;
        import_file_rows(&s.conn, &mgr, s.location_1, &fixed).unwrap();
        let refunded: i64 = s
            .conn
            .query_row(
                "SELECT SUM(amount_cents) FROM pos_entry WHERE bucket = 'refunds_cash' AND posted = 0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(refunded, 2_200);
    }

    fn with_customer(
        mut r: FileRow,
        name: &str,
        email: Option<&str>,
        phone: Option<&str>,
    ) -> FileRow {
        r.customer = Some(FileCustomer {
            reference: None,
            name: name.into(),
            email: email.map(Into::into),
            phone: phone.map(Into::into),
        });
        r
    }

    #[test]
    fn customers_in_a_file_become_visits_without_doubling() {
        let s = sample();
        file_place(&s);
        let mgr = Ctx {
            now_ns: at("2026-05-04T20:00:00Z"),
            ..ctx(MANAGER)
        };
        let ana = |id: &str, day: &str, email: &str| {
            with_customer(
                file_row(id, day, "Haircut", 5_000, TenderKind::Card),
                "Ana Lopez",
                Some(email),
                None,
            )
        };
        let rows = vec![
            ana("A1", "2026-05-01", "ana@example.com"),
            ana("A2", "2026-05-02", " ANA@example.com "),
            with_customer(
                file_row("A3", "2026-05-02", "Trim", 2_000, TenderKind::Cash),
                "Bao Tran",
                None,
                Some("(214) 555-0101"),
            ),
            // A shared family phone with another first name is another person.
            with_customer(
                file_row("A4", "2026-05-03", "Trim", 2_000, TenderKind::Cash),
                "Cam Tran",
                None,
                Some("214-555-0101"),
            ),
            // A walk-in with no customer.
            file_row("A5", "2026-05-03", "Polish", 1_500, TenderKind::Card),
        ];
        // Customer matching needs its key first; a file without customers doesn't.
        assert!(matches!(
            import_file_rows(&s.conn, &mgr, s.location_1, &rows),
            Err(CoreError::Invalid(m)) if m.contains("not ready")
        ));
        import_file_rows(&s.conn, &mgr, s.location_1, &rows[4..]).unwrap();
        customers::set_index_key(&s.conn, &[7u8; 32]).unwrap();
        let r = import_file_rows(&s.conn, &mgr, s.location_1, &rows).unwrap();
        assert_eq!((r.customers_matched, r.customers_added), (0, 3));
        let visits = |first: &str| -> i64 {
            s.conn
                .query_row(
                    "SELECT COUNT(DISTINCT o.business_day) FROM pos_order o
                     JOIN customer_link l ON l.customer_ref = o.customer_ref
                     JOIN customer c ON c.id = l.customer_id WHERE c.first_name = ?1",
                    [first],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!((visits("Ana"), visits("Bao"), visits("Cam")), (2, 1, 1));
        let stored: Option<String> = s
            .conn
            .query_row(
                "SELECT customer_ref FROM pos_order WHERE external_id = 'file:A1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stored.is_some_and(|x| x.starts_with("file:") && !x.contains("ana")));
        // The same file again adds nobody.
        let again = import_file_rows(&s.conn, &mgr, s.location_1, &rows).unwrap();
        assert_eq!((again.customers_matched, again.customers_added), (0, 0));
        let count = || -> i64 {
            s.conn
                .query_row("SELECT COUNT(*) FROM customer", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count(), 3);
        // Someone staff added by hand is matched by email, not added twice.
        s.conn
            .execute(
                "INSERT INTO customer (first_name, last_name, email, email_index, home_unit_id, created_at_ns, updated_at_ns)
                 VALUES ('Dee', 'Park', 'dee@example.com', ?1, ?2, 0, 0)",
                (
                    customers::test_email_index(&[7u8; 32], "dee@example.com"),
                    s.location_1,
                ),
            )
            .unwrap();
        let dee = vec![with_customer(
            file_row("A6", "2026-05-04", "Color", 9_000, TenderKind::Card),
            "Dee Park",
            Some("Dee@Example.com"),
            None,
        )];
        let r = import_file_rows(&s.conn, &mgr, s.location_1, &dee).unwrap();
        assert_eq!((r.customers_matched, r.customers_added), (1, 0));
        assert_eq!(visits("Dee"), 1);
        // Deleted on request: a later file with her email doesn't bring her back.
        let ana_id: i64 = s
            .conn
            .query_row(
                "SELECT id FROM customer WHERE first_name = 'Ana'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        customers::erase(&s.conn, &ctx(OWNER), ana_id).unwrap();
        let later = vec![ana("A7", "2026-05-04", "ana@example.com")];
        let r = import_file_rows(&s.conn, &mgr, s.location_1, &later).unwrap();
        assert_eq!((r.customers_matched, r.customers_added), (0, 0));
        assert_eq!(count(), 4);
        // Too long a detail names the line.
        let long = vec![with_customer(
            file_row("A8", "2026-05-04", "Trim", 2_000, TenderKind::Cash),
            &"x".repeat(201),
            None,
            Some("214-555-0102"),
        )];
        assert!(matches!(
            import_file_rows(&s.conn, &mgr, s.location_1, &long),
            Err(CoreError::Invalid(m)) if m.starts_with("line 1")
        ));
    }

    #[test]
    fn file_lines_are_checked_and_only_for_file_places() {
        let s = sample();
        let mgr = Ctx {
            now_ns: at("2026-05-03T20:00:00Z"),
            ..ctx(MANAGER)
        };
        let ok_row = file_row("A1", "2026-05-01", "Haircut", 5_000, TenderKind::Card);
        assert!(matches!(
            import_file_rows(&s.conn, &mgr, s.location_1, std::slice::from_ref(&ok_row)),
            Err(CoreError::Invalid(m)) if m.contains("File import")
        ));
        file_place(&s);
        for (bad, why) in [
            (
                FileRow {
                    day: "2026-02-30".into(),
                    ..ok_row.clone()
                },
                "real date",
            ),
            (
                FileRow {
                    day: "2026-06-01".into(),
                    ..ok_row.clone()
                },
                "future",
            ),
            (
                FileRow {
                    net_cents: -5,
                    ..ok_row.clone()
                },
                "positive",
            ),
            (
                FileRow {
                    sale_id: " ".into(),
                    ..ok_row.clone()
                },
                "id",
            ),
        ] {
            let err =
                import_file_rows(&s.conn, &mgr, s.location_1, &[ok_row.clone(), bad]).unwrap_err();
            assert!(
                matches!(&err, CoreError::Invalid(m) if m.starts_with("line 2") && m.contains(why)),
                "{err:?}"
            );
        }
        let split = FileRow {
            day: "2026-05-02".into(),
            item: "Color".into(),
            ..ok_row.clone()
        };
        assert!(import_file_rows(&s.conn, &mgr, s.location_1, &[ok_row.clone(), split]).is_err());
        assert_eq!(
            s.conn
                .query_row("SELECT COUNT(*) FROM pos_order", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0,
            "nothing stored from refused calls"
        );
        // Staff can't import; the accountant can, at their company's place.
        assert!(matches!(
            import_file_rows(
                &s.conn,
                &ctx(STAFF),
                s.location_1,
                std::slice::from_ref(&ok_row)
            ),
            Err(CoreError::Denied(_))
        ));
        let acc = Ctx {
            now_ns: mgr.now_ns,
            ..ctx(ACCOUNTANT)
        };
        assert!(import_file_rows(&s.conn, &acc, s.location_1, &[ok_row]).is_ok());
        save_file_mapping(&s.conn, &mgr, s.location_1, r#"{"sale_id":"Ticket"}"#).unwrap();
        assert_eq!(
            file_mapping(&s.conn, &acc, s.location_1)
                .unwrap()
                .as_deref(),
            Some(r#"{"sale_id":"Ticket"}"#)
        );
        assert!(save_file_mapping(&s.conn, &mgr, s.location_1, &"x".repeat(5000)).is_err());
    }
}
