//! Plaid bank feeds, read-only (#88; decision 0020 #2), alongside SimpleFIN.
//!
//! The owner or an admin pastes Plaid's client id and secret on the Integrations
//! page (the live key waits 24 hours; the sandbox key is for test banks). They then
//! sign in to a bank through Plaid Link there: the canister makes a link token,
//! Plaid's script (on that page only, 0003 #17) gives back a public token, and the
//! canister trades it for the item's access token, which only [`due_items`] and
//! [`token_for_removal`] read back, to make the call. A live bank connection waits
//! 24 hours before it reads and the owner is emailed (0003 #9).
//!
//! Accountants then pick a Plaid account for a bank account on the Bank feeds
//! tab, as with SimpleFIN. The timer reads each started item with
//! `/transactions/sync` from its stored cursor, a few pages a run, and stores the
//! posted lines and the new cursor in one transaction. A read that fails stores
//! nothing and keeps the cursor, and lines are kept by Plaid's transaction id, so an
//! interrupted read resumes without duplicates. Pending lines are left out; Plaid
//! sends the posted line under a new id once it posts.
//!
//! This module holds no ICP code: the canister makes the calls with the bodies
//! built here and hands the replies to the parsers.

use crate::access::{self, cap};
use crate::bank::{self, ImportRow, Source};
use crate::feeds::Provider;
use crate::integrations::{self, HIGH_RISK_DELAY_NS};
use crate::{audit, email, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const SANDBOX_HOST: &str = "https://sandbox.plaid.com";
pub const PRODUCTION_HOST: &str = "https://production.plaid.com";
/// Lines per page. A Plaid transaction is about 1 to 2 KB of JSON, so a page
/// stays well under the 256 KB reply cap.
pub const PAGE_COUNT: u32 = 100;
/// Pages read per item per run. A replicated read is one request from every node
/// (13 on an application subnet), and Plaid allows 50 `/transactions/sync` calls
/// a minute per item, so a run stops at 3 pages and the next one follows shortly.
pub const PAGES_PER_RUN: u32 = 3;
/// Least time between two reads of an item, unless more pages are waiting.
pub const MIN_GAP_NS: u64 = 60 * 60 * 1_000_000_000;
/// How far back a linked account's lines are taken (as with SimpleFIN).
pub const FIRST_READ_DAYS: i64 = crate::simplefin::FIRST_READ_DAYS;
/// Plaid's own history request on a new item.
pub const DAYS_REQUESTED: u32 = 90;

/// Plaid's client id and secret, pasted as `client_id:secret`.
#[derive(Clone, PartialEq, Eq)]
pub struct Keys {
    pub client_id: String,
    pub secret: String,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(..)")
    }
}

impl Keys {
    pub fn parse(text: &str) -> Option<Keys> {
        let (id, secret) = text.trim().split_once(':')?;
        let ok =
            |s: &str| (10..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric());
        (ok(id) && ok(secret)).then(|| Keys {
            client_id: id.into(),
            secret: secret.into(),
        })
    }
}

/// The Plaid host for a service key.
pub fn host(service: &str) -> &'static str {
    if service == integrations::PLAID_SANDBOX.key {
        SANDBOX_HOST
    } else {
        PRODUCTION_HOST
    }
}

/// Which Plaid key to use now: the live one once started, else the sandbox one
/// while the live card isn't connected. `(service, keys)`.
pub fn keys(conn: &Connection, now_ns: u64) -> CoreResult<Option<(&'static str, Keys)>> {
    let live = integrations::secret_for(conn, now_ns, integrations::PLAID.key)?;
    if let Some((k, _)) = live {
        return Ok(Keys::parse(&k).map(|k| (integrations::PLAID.key, k)));
    }
    let live_waiting = integrations::status_of(conn, integrations::PLAID.key)?.is_some();
    if live_waiting {
        return Ok(None);
    }
    let sandbox = integrations::secret_for(conn, now_ns, integrations::PLAID_SANDBOX.key)?;
    Ok(sandbox.and_then(|(k, _)| Keys::parse(&k).map(|k| (integrations::PLAID_SANDBOX.key, k))))
}

fn with_keys(keys: &Keys, mut body: Value) -> Vec<u8> {
    body["client_id"] = json!(keys.client_id);
    body["secret"] = json!(keys.secret);
    body.to_string().into_bytes()
}

/// `POST /link/token/create`: a link token for Plaid Link, transactions only.
/// `user_ref` is an opaque id (no personal data, as Plaid asks).
pub fn link_token_body(keys: &Keys, user_ref: &str) -> Vec<u8> {
    with_keys(
        keys,
        json!({
            "client_name": "Business OS",
            "language": "en",
            "country_codes": ["US"],
            "user": { "client_user_id": user_ref },
            "products": ["transactions"],
            "transactions": { "days_requested": DAYS_REQUESTED },
        }),
    )
}

/// `POST /item/public_token/exchange`.
pub fn exchange_body(keys: &Keys, public_token: &str) -> Vec<u8> {
    with_keys(keys, json!({ "public_token": public_token }))
}

/// `POST /accounts/get`, `POST /item/remove`: just the access token.
pub fn token_body(keys: &Keys, access_token: &str) -> Vec<u8> {
    with_keys(keys, json!({ "access_token": access_token }))
}

/// `POST /transactions/sync` from a cursor (none: the whole history).
pub fn sync_body(keys: &Keys, access_token: &str, cursor: Option<&str>) -> Vec<u8> {
    let mut b = json!({ "access_token": access_token, "count": PAGE_COUNT });
    if let Some(c) = cursor.filter(|c| !c.is_empty()) {
        b["cursor"] = json!(c);
    }
    with_keys(keys, b)
}

/// Drops the parts of a reply that differ from node to node (the request id and
/// the live balances), so a replicated read agrees. Anything that isn't JSON
/// passes as it is.
pub fn normalize(body: &[u8]) -> Vec<u8> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(mut m)) => {
            m.remove("request_id");
            m.remove("accounts");
            Value::Object(m).to_string().into_bytes()
        }
        _ => body.to_vec(),
    }
}

#[derive(Deserialize, Default)]
struct RawError {
    #[serde(default)]
    error_code: String,
    #[serde(default)]
    error_message: String,
    #[serde(default)]
    display_message: Option<String>,
}

/// A Plaid error as text for a status card, with the code Plaid gives.
fn error_text(status: u16, body: &[u8]) -> String {
    let e: RawError = serde_json::from_slice(body).unwrap_or_default();
    if e.error_code.is_empty() {
        return format!("Plaid answered {status}");
    }
    let msg = e
        .display_message
        .filter(|m| !m.is_empty())
        .unwrap_or(e.error_message);
    let msg: String = msg.chars().take(160).collect();
    let hint = match e.error_code.as_str() {
        "ITEM_LOGIN_REQUIRED" | "PENDING_EXPIRATION" | "ACCESS_NOT_GRANTED" => {
            " Remove this bank on the Integrations page and connect it again."
        }
        "INVALID_API_KEYS" => " Check the client id and secret on the Plaid card.",
        _ => "",
    };
    format!(
        "Plaid: {} ({}).{hint}",
        msg.trim_end_matches('.'),
        e.error_code
    )
}

fn ok_json<'a, T: Deserialize<'a>>(status: u16, body: &'a [u8]) -> Result<T, String> {
    if status != 200 {
        return Err(error_text(status, body));
    }
    serde_json::from_slice(body).map_err(|_| "Plaid's reply could not be read".to_string())
}

/// The link token from `/link/token/create`.
pub fn parse_link_token(status: u16, body: &[u8]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct R {
        link_token: String,
    }
    ok_json::<R>(status, body).map(|r| r.link_token)
}

/// `(access_token, item_id)` from `/item/public_token/exchange`.
pub fn parse_exchange(status: u16, body: &[u8]) -> Result<(String, String), String> {
    #[derive(Deserialize)]
    struct R {
        access_token: String,
        item_id: String,
    }
    let r: R = ok_json(status, body)?;
    let fine = |s: &str| !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control);
    if !fine(&r.access_token) || !fine(&r.item_id) {
        return Err("Plaid's reply could not be read".into());
    }
    Ok((r.access_token, r.item_id))
}

/// An account Plaid shows for an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub mask: String,
    pub currency: String,
    pub balance_cents: Option<i64>,
}

fn to_cents(x: f64) -> Option<i64> {
    let c = (x * 100.0).round();
    (c.is_finite() && c.abs() < 1e15).then_some(c as i64)
}

fn clip(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// The accounts from `/accounts/get`.
pub fn parse_accounts(status: u16, body: &[u8]) -> Result<Vec<Account>, String> {
    #[derive(Deserialize, Default)]
    struct Bal {
        #[serde(default)]
        current: Option<f64>,
        #[serde(default)]
        iso_currency_code: Option<String>,
    }
    #[derive(Deserialize)]
    struct A {
        account_id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        mask: Option<String>,
        #[serde(default)]
        balances: Bal,
    }
    #[derive(Deserialize)]
    struct R {
        accounts: Vec<A>,
    }
    let r: R = ok_json(status, body)?;
    Ok(r.accounts
        .into_iter()
        .filter(|a| !a.account_id.is_empty() && a.account_id.len() <= 200)
        .take(50)
        .map(|a| Account {
            id: a.account_id,
            name: clip(&a.name, 120),
            mask: clip(&a.mask.unwrap_or_default(), 8),
            currency: clip(&a.balances.iso_currency_code.unwrap_or_default(), 3),
            balance_cents: a.balances.current.and_then(to_cents),
        })
        .collect())
}

/// A posted line from `/transactions/sync`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub account_id: String,
    /// YYYY-MM-DD, the day it posted.
    pub date: String,
    /// Positive is money in (Plaid's sign is the other way round).
    pub amount_cents: i64,
    pub description: String,
    pub currency: String,
}

/// One `/transactions/sync` page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub lines: Vec<Line>,
    /// Pending lines left out.
    pub pending: u32,
    /// Lines Plaid changed or removed after they were sent (left as they are in
    /// the inbox; an accountant can ignore one).
    pub changed: u32,
    pub next_cursor: String,
    pub has_more: bool,
}

/// Parses a `/transactions/sync` page.
pub fn parse_sync(status: u16, body: &[u8]) -> Result<Page, String> {
    #[derive(Deserialize)]
    struct T {
        transaction_id: String,
        account_id: String,
        amount: f64,
        #[serde(default)]
        date: String,
        #[serde(default)]
        pending: bool,
        #[serde(default)]
        merchant_name: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        iso_currency_code: Option<String>,
    }
    #[derive(Deserialize)]
    struct R {
        #[serde(default)]
        added: Vec<T>,
        #[serde(default)]
        modified: Vec<Value>,
        #[serde(default)]
        removed: Vec<Value>,
        next_cursor: String,
        #[serde(default)]
        has_more: bool,
    }
    let r: R = ok_json(status, body)?;
    let mut page = Page {
        changed: (r.modified.len() + r.removed.len()) as u32,
        next_cursor: r.next_cursor,
        has_more: r.has_more,
        ..Page::default()
    };
    if page.next_cursor.len() > 1024 || page.next_cursor.chars().any(char::is_control) {
        return Err("Plaid's reply could not be read".into());
    }
    for t in r.added {
        if t.pending {
            page.pending += 1;
            continue;
        }
        let Some(cents) = to_cents(t.amount) else {
            continue;
        };
        let description = t
            .name
            .filter(|n| !n.trim().is_empty())
            .or(t.merchant_name)
            .unwrap_or_default();
        page.lines.push(Line {
            id: t.transaction_id,
            account_id: t.account_id,
            date: t.date,
            amount_cents: -cents,
            description: clip(&description, 200),
            currency: t.iso_currency_code.unwrap_or_default(),
        });
    }
    Ok(page)
}

// ---- stored items ----

/// A bank signed in through Plaid Link (no token).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub item_id: String,
    pub institution: String,
    pub sandbox: bool,
    pub accounts: Vec<Account>,
    /// When a waiting connection starts reading; `None` once it has started.
    pub starts_at_ns: Option<u64>,
    pub last_read_ns: Option<u64>,
    pub last_error: Option<String>,
}

fn accounts_of(conn: &Connection, item_id: &str) -> CoreResult<Vec<Account>> {
    let mut s = conn.prepare_cached(
        "SELECT account_id, name, mask, currency, balance_cents FROM plaid_account
         WHERE item_id = ?1 ORDER BY name, account_id",
    )?;
    let rows = s.query_map([item_id], |r| {
        Ok(Account {
            id: r.get(0)?,
            name: r.get(1)?,
            mask: r.get(2)?,
            currency: r.get(3)?,
            balance_cents: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn all_items(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Item>> {
    let mut s = conn.prepare_cached(
        "SELECT item_id, institution, service, active_from_ns, last_read_ns, last_error
         FROM plaid_item ORDER BY institution, item_id",
    )?;
    let rows = s
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, inst, service, from, read, err)| {
            Ok(Item {
                accounts: accounts_of(conn, &id)?,
                item_id: id,
                institution: inst,
                sandbox: service == integrations::PLAID_SANDBOX.key,
                starts_at_ns: ((from as u64) > now_ns).then_some(from as u64),
                last_read_ns: read.map(|n| n as u64),
                last_error: err,
            })
        })
        .collect()
}

/// The banks signed in through Plaid (owner and admins).
pub fn items(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Item>> {
    integrations::guard(conn, ctx)?;
    all_items(conn, ctx.now_ns)
}

/// Checks the caller may connect a bank and returns the key to use.
pub fn begin_connect(conn: &Connection, ctx: &Ctx) -> CoreResult<(&'static str, Keys)> {
    integrations::guard(conn, ctx)?;
    keys(conn, ctx.now_ns)?.ok_or_else(|| {
        CoreError::Invalid(
            "connect Plaid on this page first; a new live key starts after its 24-hour wait".into(),
        )
    })
}

/// Saves a bank just signed in through Plaid Link, with its accounts. A live
/// one waits 24 hours before it reads; the owner is emailed either way.
pub fn save_item(
    conn: &Connection,
    ctx: &Ctx,
    service: &str,
    item_id: &str,
    access_token: &str,
    institution: &str,
    accounts: &[Account],
) -> CoreResult<Item> {
    let root = integrations::guard(conn, ctx)?;
    let sandbox = service == integrations::PLAID_SANDBOX.key;
    if !sandbox && service != integrations::PLAID.key {
        return Err(CoreError::Invalid("unknown Plaid key".into()));
    }
    let institution = {
        let i = clip(institution.trim(), 120);
        if i.is_empty() {
            "Bank".to_string()
        } else {
            i
        }
    };
    let active_from = if sandbox {
        ctx.now_ns
    } else {
        ctx.now_ns.saturating_add(HIGH_RISK_DELAY_NS)
    };
    conn.execute(
        "INSERT INTO plaid_item (item_id, service, access_token, institution, cursor,
             active_from_ns, connected_by, connected_at_ns)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7)
         ON CONFLICT (item_id) DO UPDATE SET service = ?2, access_token = ?3, institution = ?4,
             active_from_ns = ?5, connected_by = ?6, connected_at_ns = ?7, last_error = NULL",
        rusqlite::params![
            item_id,
            service,
            access_token.as_bytes(),
            &institution,
            active_from as i64,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    for a in accounts {
        conn.execute(
            "INSERT INTO plaid_account (account_id, item_id, name, mask, currency, balance_cents)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (account_id) DO UPDATE SET item_id = ?2, name = ?3, mask = ?4,
                 currency = ?5, balance_cents = ?6",
            rusqlite::params![a.id, item_id, a.name, a.mask, a.currency, a.balance_cents],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("integration.plaid.connect")
            .node(root)
            .record(&format!("plaid_item:{item_id}"))
            .after(format!("{service}|{institution}|{}", accounts.len()).as_bytes()),
    )?;
    let mut text = format!(
        "{institution} was connected through Plaid by {} ({} account{}).",
        ctx.actor,
        accounts.len(),
        if accounts.len() == 1 { "" } else { "s" }
    );
    if sandbox {
        text.push_str(" It is a sandbox bank with test data.");
    } else {
        text.push_str(" It starts reading in 24 hours.");
    }
    text.push_str(" If you didn't expect this, open Admin, Integrations and remove it.");
    email::notify_owner(
        conn,
        ctx,
        &format!("{institution} connected through Plaid"),
        &text,
    )?;
    all_items(conn, ctx.now_ns)?
        .into_iter()
        .find(|i| i.item_id == item_id)
        .ok_or_else(|| CoreError::NotFound("that bank".into()))
}

/// The key and token to tell Plaid a bank is removed (owner and admins).
pub fn token_for_removal(
    conn: &Connection,
    ctx: &Ctx,
    item_id: &str,
) -> CoreResult<(String, String)> {
    integrations::guard(conn, ctx)?;
    let row: Option<(String, Vec<u8>)> = conn
        .query_row(
            "SELECT service, access_token FROM plaid_item WHERE item_id = ?1",
            [item_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (service, token) = row.ok_or_else(|| CoreError::NotFound("that bank".into()))?;
    Ok((service, String::from_utf8_lossy(&token).into_owned()))
}

/// Removes a bank and its accounts' feeds; lines already in the inbox stay.
/// `told_plaid` says whether Plaid confirmed the removal (it bills per bank).
pub fn remove_item(
    conn: &Connection,
    ctx: &Ctx,
    item_id: &str,
    told_plaid: bool,
) -> CoreResult<()> {
    let root = integrations::guard(conn, ctx)?;
    let institution: String = conn
        .query_row(
            "SELECT institution FROM plaid_item WHERE item_id = ?1",
            [item_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("that bank".into()))?;
    conn.execute(
        "DELETE FROM bank_feed WHERE provider = 'plaid' AND provider_account_id IN
             (SELECT account_id FROM plaid_account WHERE item_id = ?1)",
        [item_id],
    )?;
    conn.execute("DELETE FROM plaid_account WHERE item_id = ?1", [item_id])?;
    conn.execute("DELETE FROM plaid_item WHERE item_id = ?1", [item_id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("integration.plaid.remove")
            .node(root)
            .record(&format!("plaid_item:{item_id}"))
            .after(format!("told_plaid={told_plaid}").as_bytes()),
    )?;
    let mut text = format!("{institution} was removed from Plaid by {}.", ctx.actor);
    if !told_plaid {
        text.push_str(
            " Plaid could not be told; remove it in the Plaid dashboard too so it stops counting.",
        );
    }
    email::notify_owner(
        conn,
        ctx,
        &format!("{institution} removed from Plaid"),
        &text,
    )?;
    Ok(())
}

/// The Plaid accounts of started banks, for the bank feed picker (`bank.operate`).
pub fn picker_accounts(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
) -> CoreResult<Vec<(String, Account)>> {
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    let mut out = Vec::new();
    for item in all_items(conn, ctx.now_ns)? {
        if item.starts_at_ns.is_some() {
            continue;
        }
        for a in item.accounts {
            // Only this company's accounts (#195).
            if crate::feed_accounts::pickable(conn, entity, crate::feeds::Provider::Plaid, &a.id)? {
                out.push((item.institution.clone(), a));
            }
        }
    }
    Ok(out)
}

/// True when a Plaid account exists (for linking).
pub fn account_exists(conn: &Connection, account_id: &str) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM plaid_account WHERE account_id = ?1)",
        [account_id],
        |r| r.get(0),
    )?)
}

/// Makes an item read its history again (an account of it was just linked).
pub(crate) fn reread(conn: &Connection, account_id: &str) -> CoreResult<()> {
    conn.execute(
        "UPDATE plaid_item SET cursor = NULL, has_more = 0 WHERE item_id =
             (SELECT item_id FROM plaid_account WHERE account_id = ?1)",
        [account_id],
    )?;
    Ok(())
}

/// An item due for a read: `(item_id, service, access_token, cursor)`.
#[derive(Clone, PartialEq, Eq)]
pub struct Due {
    pub item_id: String,
    pub service: String,
    pub access_token: String,
    pub cursor: Option<String>,
}

/// Started items with a linked account, not read in the last hour (or with
/// pages waiting). System only.
pub fn due_items(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Due>> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system reads keys".into()));
    }
    let mut s = conn.prepare_cached(
        "SELECT i.item_id, i.service, i.access_token, i.cursor FROM plaid_item i
         WHERE i.active_from_ns <= ?1
           AND (i.has_more = 1 OR i.last_read_ns IS NULL OR i.last_read_ns <= ?2)
           AND EXISTS (SELECT 1 FROM plaid_account a
                       JOIN bank_feed f ON f.provider = 'plaid' AND f.provider_account_id = a.account_id
                       JOIN bank_account b ON b.id = f.bank_account_id AND b.archived = 0
                       WHERE a.item_id = i.item_id)
         ORDER BY i.item_id",
    )?;
    let rows = s.query_map(
        (
            ctx.now_ns as i64,
            ctx.now_ns.saturating_sub(MIN_GAP_NS) as i64,
        ),
        |r| {
            Ok(Due {
                item_id: r.get(0)?,
                service: r.get(1)?,
                access_token: String::from_utf8_lossy(&r.get::<_, Vec<u8>>(2)?).into_owned(),
                cursor: r.get(3)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What a read stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    pub added: u32,
    pub already: u32,
    pub skipped: u32,
}

/// Stores a read's pages for one item and moves its cursor on. System only, in
/// the caller's transaction: a read that fails to store moves nothing. Lines of
/// accounts not linked, in another currency, or from before 30 days ahead of the
/// account's link are left out.
pub fn apply(conn: &Connection, ctx: &Ctx, item_id: &str, pages: &[Page]) -> CoreResult<Stored> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(
            "only the system stores feed reads".into(),
        ));
    }
    let Some(last) = pages.last() else {
        return Ok(Stored::default());
    };
    let mut out = Stored::default();
    let mut touched: Vec<(i64, u32)> = Vec::new();
    for line in pages.iter().flat_map(|p| &p.lines) {
        let linked: Option<(i64, String, i64)> = conn
            .query_row(
                "SELECT f.bank_account_id, n.time_zone, f.linked_at_ns FROM bank_feed f
                 JOIN plaid_account a ON a.account_id = f.provider_account_id
                 JOIN bank_account b ON b.id = f.bank_account_id
                 JOIN node n ON n.id = b.legal_entity_id
                 WHERE f.provider = 'plaid' AND f.provider_account_id = ?1
                   AND a.item_id = ?2 AND b.archived = 0",
                (&line.account_id, item_id),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((bank_account, tz, linked_at)) = linked else {
            continue;
        };
        if !line.currency.is_empty() && line.currency != "USD" {
            continue;
        }
        let first_day = localtime::add_days(
            &localtime::local_date(linked_at as u64, &tz),
            -FIRST_READ_DAYS,
        )
        .unwrap_or_default();
        if line.amount_cents == 0
            || localtime::day_number(&line.date).is_none()
            || line.date < first_day
        {
            out.skipped += 1;
            continue;
        }
        let row = ImportRow {
            posted_on: line.date.clone(),
            amount_cents: line.amount_cents,
            description: if line.description.trim().is_empty() {
                "Bank line".into()
            } else {
                line.description.clone()
            },
            provider_id: Some(line.id.clone()),
            occurrence: 1,
        };
        match bank::insert_line(conn, ctx, bank_account, &row, Source::Plaid, None) {
            Ok(true) => {
                out.added += 1;
                match touched.iter_mut().find(|(a, _)| *a == bank_account) {
                    Some((_, n)) => *n += 1,
                    None => touched.push((bank_account, 1)),
                }
            }
            Ok(false) => out.already += 1,
            Err(CoreError::Invalid(_)) => out.skipped += 1,
            Err(e) => return Err(e),
        }
    }
    for (bank_account, n) in touched {
        conn.execute(
            "UPDATE bank_feed SET lines_added = lines_added + ?2 WHERE bank_account_id = ?1",
            (bank_account, n as i64),
        )?;
        // New lines go through the company's bank rules, as an imported file does (#89).
        crate::matching::apply_rules(conn, ctx, bank_account)?;
    }
    conn.execute(
        "UPDATE plaid_item SET cursor = ?2, has_more = ?3, last_read_ns = ?4, last_error = NULL
         WHERE item_id = ?1",
        rusqlite::params![
            item_id,
            (!last.next_cursor.is_empty()).then_some(&last.next_cursor),
            last.has_more,
            ctx.now_ns as i64
        ],
    )?;
    if out.added > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.feed.read")
                .record(&format!("feed:{}:{item_id}", Provider::Plaid.key()))
                .after(format!("added={} already={}", out.added, out.already).as_bytes()),
        )?;
    }
    Ok(out)
}

/// Records a failed read; the cursor stays, so the next run tries again.
pub fn fail(conn: &Connection, ctx: &Ctx, item_id: &str, error: &str) -> CoreResult<()> {
    let msg: String = error.chars().take(240).collect();
    conn.execute(
        "UPDATE plaid_item SET last_read_ns = ?2, last_error = ?3, has_more = 0 WHERE item_id = ?1",
        rusqlite::params![item_id, ctx.now_ns as i64, msg],
    )?;
    Ok(())
}

/// Errors of started banks, for the Bank feeds tab.
pub fn notes(conn: &Connection) -> CoreResult<Vec<String>> {
    let mut s = conn.prepare_cached(
        "SELECT institution, last_error FROM plaid_item WHERE last_error IS NOT NULL
         ORDER BY institution",
    )?;
    let rows = s.query_map([], |r| {
        Ok(format!(
            "{}: {}",
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The latest read of any Plaid bank.
pub fn last_read_ns(conn: &Connection) -> CoreResult<Option<u64>> {
    let n: Option<i64> =
        conn.query_row("SELECT MAX(last_read_ns) FROM plaid_item", [], |r| r.get(0))?;
    Ok(n.map(|n| n as u64))
}

#[cfg(any(test, feature = "test-util"))]
pub mod fixtures {
    /// A `/transactions/sync` page as Plaid's sandbox sends it (trimmed), with a
    /// posted line in, one out, one pending and one changed.
    pub const SYNC_PAGE_1: &str = r#"{
      "accounts": [{"account_id": "PLAID-CHK", "balances": {"current": 1200.5}}],
      "added": [
        {"transaction_id": "tx-1", "account_id": "PLAID-CHK", "amount": -500.25,
         "date": "2026-05-04", "pending": false, "name": "DEPOSIT SQUARE INC",
         "merchant_name": null, "iso_currency_code": "USD"},
        {"transaction_id": "tx-2", "account_id": "PLAID-CHK", "amount": 42.1,
         "date": "2026-05-05", "pending": false, "name": "OFFICE DEPOT 123",
         "merchant_name": "Office Depot", "iso_currency_code": "USD"},
        {"transaction_id": "tx-p", "account_id": "PLAID-CHK", "amount": 9.99,
         "date": "2026-05-09", "pending": true, "name": "COFFEE",
         "iso_currency_code": "USD"}
      ],
      "modified": [],
      "removed": [{"transaction_id": "tx-0", "account_id": "PLAID-CHK"}],
      "next_cursor": "CURSOR-1",
      "has_more": true,
      "request_id": "abc123"
    }"#;

    /// The next page: one more line and the same line again (a retried page).
    pub const SYNC_PAGE_2: &str = r#"{
      "added": [
        {"transaction_id": "tx-3", "account_id": "PLAID-CHK", "amount": 15,
         "date": "2026-05-08", "pending": false, "name": "INTEREST CHARGE",
         "iso_currency_code": "USD"},
        {"transaction_id": "tx-2", "account_id": "PLAID-CHK", "amount": 42.1,
         "date": "2026-05-05", "pending": false, "name": "OFFICE DEPOT 123",
         "iso_currency_code": "USD"}
      ],
      "modified": [], "removed": [],
      "next_cursor": "CURSOR-2", "has_more": false, "request_id": "def456"
    }"#;

    pub const ACCOUNTS: &str = r#"{
      "accounts": [
        {"account_id": "PLAID-CHK", "name": "Plaid Checking", "mask": "0000",
         "balances": {"current": 110.0, "iso_currency_code": "USD"}},
        {"account_id": "PLAID-SAV", "name": "Plaid Saving", "mask": "1111",
         "balances": {"current": 210.0, "iso_currency_code": "USD"}}
      ],
      "item": {"item_id": "ITEM-1"},
      "request_id": "r1"
    }"#;
}

#[cfg(test)]
mod tests {
    /// Gives every Plaid account to company A (#195).
    fn give_all(s: &crate::fixture::Sample) {
        let ids: Vec<String> = s
            .conn
            .prepare("SELECT account_id FROM plaid_account")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for id in ids {
            crate::feed_accounts::assign(
                &s.conn,
                &ctx(crate::fixture::OWNER),
                Provider::Plaid,
                &id,
                Some(s.company_a),
            )
            .unwrap();
        }
    }

    use super::fixtures::*;
    use super::*;
    use crate::bank::{AccountInput, AccountKind, LineFilter, UnitFrom};
    use crate::feeds;
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, ADMIN, MANAGER, OWNER};

    const KEY: &str = "0123456789abcdef01234567:abcdef0123456789abcdef0123456";

    fn bank_account(s: &Sample) -> i64 {
        let cash: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating".into(),
                institution: "Sample Bank".into(),
                last4: "0000".into(),
                kind: AccountKind::Checking,
                ledger_account_id: cash,
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap()
    }

    fn at(c: Ctx, now: u64) -> Ctx {
        Ctx { now_ns: now, ..c }
    }

    #[test]
    fn keys_and_bodies() {
        assert!(Keys::parse("short:key").is_none());
        assert!(Keys::parse("no-colon-here-at-all").is_none());
        let k = Keys::parse(KEY).unwrap();
        assert_eq!(format!("{k:?}"), "Keys(..)");
        let b: Value = serde_json::from_slice(&sync_body(&k, "access-x", None)).unwrap();
        assert_eq!(b["client_id"], "0123456789abcdef01234567");
        assert_eq!(b["count"], PAGE_COUNT);
        assert!(b.get("cursor").is_none());
        let b: Value = serde_json::from_slice(&sync_body(&k, "access-x", Some("C1"))).unwrap();
        assert_eq!(b["cursor"], "C1");
        let b: Value = serde_json::from_slice(&link_token_body(&k, "bos-1")).unwrap();
        assert_eq!(b["products"][0], "transactions");
        assert_eq!(b["user"]["client_user_id"], "bos-1");
        assert_eq!(host("plaid-sandbox"), SANDBOX_HOST);
        assert_eq!(host("plaid"), PRODUCTION_HOST);
    }

    #[test]
    fn replies_parse_and_replicas_agree() {
        let p = parse_sync(200, SYNC_PAGE_1.as_bytes()).unwrap();
        assert_eq!(p.lines.len(), 2);
        assert_eq!(p.pending, 1);
        assert_eq!(p.changed, 1);
        assert!(p.has_more);
        assert_eq!(p.lines[0].amount_cents, 50_025);
        assert_eq!(p.lines[1].amount_cents, -4_210);
        assert_eq!(p.lines[1].description, "OFFICE DEPOT 123");
        // Two nodes' replies differ only in the request id and balances.
        let other = SYNC_PAGE_1
            .replace("abc123", "zzz999")
            .replace("1200.5", "1199.5");
        assert_eq!(
            normalize(SYNC_PAGE_1.as_bytes()),
            normalize(other.as_bytes())
        );
        assert_eq!(normalize(b"not json"), b"not json");
        let a = parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].balance_cents, Some(11_000));
        let err = br#"{"error_type":"ITEM_ERROR","error_code":"ITEM_LOGIN_REQUIRED","error_message":"the login details of this item have changed","display_message":null,"request_id":"x"}"#;
        let e = parse_sync(400, err).unwrap_err();
        assert!(
            e.contains("ITEM_LOGIN_REQUIRED") && e.contains("connect it again"),
            "{e}"
        );
        assert_eq!(
            parse_exchange(
                200,
                br#"{"access_token":"access-sandbox-1","item_id":"ITEM-1","request_id":"q"}"#
            )
            .unwrap(),
            ("access-sandbox-1".into(), "ITEM-1".into())
        );
        assert_eq!(
            parse_link_token(200, br#"{"link_token":"link-sandbox-1"}"#).unwrap(),
            "link-sandbox-1"
        );
    }

    #[test]
    fn a_new_live_bank_waits_24_hours_and_the_owner_is_emailed() {
        let s = sample();
        email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let now = 1_778_425_200 * 1_000_000_000u64; // May 10, 2026
                                                    // Only integrations managers connect keys and banks.
        assert!(
            integrations::connect(&s.conn, &at(ctx(ACCOUNTANT), now), "plaid", KEY, None).is_err()
        );
        assert!(integrations::connect(
            &s.conn,
            &at(ctx(ADMIN), now),
            "plaid",
            "not-a-plaid-key",
            None
        )
        .is_err());
        integrations::connect(&s.conn, &at(ctx(ADMIN), now), "plaid", KEY, None).unwrap();
        // The live key waits its own 24 hours, and the sandbox isn't used meanwhile.
        assert!(begin_connect(&s.conn, &at(ctx(ADMIN), now)).is_err());
        let later = now + HIGH_RISK_DELAY_NS;
        let (service, _) = begin_connect(&s.conn, &at(ctx(ADMIN), later)).unwrap();
        assert_eq!(service, "plaid");
        assert!(begin_connect(&s.conn, &at(ctx(MANAGER), later)).is_err());
        let before = email::counts(&s.conn).unwrap().0;
        let accounts = parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
        let item = save_item(
            &s.conn,
            &at(ctx(ADMIN), later),
            service,
            "ITEM-1",
            "access-1",
            "First Platypus Bank",
            &accounts,
        )
        .unwrap();
        assert_eq!(item.starts_at_ns, Some(later + HIGH_RISK_DELAY_NS));
        assert_eq!(email::counts(&s.conn).unwrap().0, before + 1);
        // Waiting banks aren't offered to link and aren't read.
        let acct = bank_account(&s);
        assert!(
            picker_accounts(&s.conn, &at(ctx(ACCOUNTANT), later), s.company_a)
                .unwrap()
                .is_empty()
        );
        give_all(&s);
        feeds::link(
            &s.conn,
            &at(ctx(ACCOUNTANT), later),
            acct,
            Provider::Plaid,
            "PLAID-CHK",
            "Plaid Checking",
        )
        .unwrap();
        assert!(due_items(&s.conn, &Ctx::system(later)).unwrap().is_empty());
        let started = later + HIGH_RISK_DELAY_NS;
        assert_eq!(
            picker_accounts(&s.conn, &at(ctx(ACCOUNTANT), started), s.company_a)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(due_items(&s.conn, &Ctx::system(started)).unwrap().len(), 1);
        // The token never leaves through the listing.
        let listed = items(&s.conn, &at(ctx(OWNER), started)).unwrap();
        assert!(!format!("{listed:?}").contains("access-1"));
        assert!(due_items(&s.conn, &at(ctx(OWNER), started)).is_err());
    }

    #[test]
    fn an_interrupted_sync_resumes_without_duplicates() {
        let s = sample();
        let now = 1_778_425_200 * 1_000_000_000u64;
        integrations::connect(&s.conn, &at(ctx(ADMIN), now), "plaid-sandbox", KEY, None).unwrap();
        let (service, _) = begin_connect(&s.conn, &at(ctx(ADMIN), now)).unwrap();
        assert_eq!(service, "plaid-sandbox");
        let accounts = parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
        let item = save_item(
            &s.conn,
            &at(ctx(ADMIN), now),
            service,
            "ITEM-1",
            "access-1",
            "",
            &accounts,
        )
        .unwrap();
        assert_eq!(item.starts_at_ns, None, "sandbox banks start at once");
        let acct = bank_account(&s);
        assert!(feeds::link(
            &s.conn,
            &at(ctx(ACCOUNTANT), now),
            acct,
            Provider::Plaid,
            "NOPE",
            "x"
        )
        .is_err());
        give_all(&s);
        feeds::link(
            &s.conn,
            &at(ctx(ACCOUNTANT), now),
            acct,
            Provider::Plaid,
            "PLAID-CHK",
            "Plaid Checking",
        )
        .unwrap();
        let sys = Ctx::system(now);
        let due = due_items(&s.conn, &sys).unwrap();
        assert_eq!(due[0].cursor, None);
        let p1 = parse_sync(200, SYNC_PAGE_1.as_bytes()).unwrap();
        // Page 1 is stored, then the read stops (its next page fails).
        let got = apply(&s.conn, &sys, "ITEM-1", std::slice::from_ref(&p1)).unwrap();
        assert_eq!(got.added, 2);
        fail(&s.conn, &sys, "ITEM-1", "Plaid answered 500").unwrap();
        assert_eq!(
            notes(&s.conn).unwrap(),
            vec!["Bank: Plaid answered 500".to_string()]
        );
        // The next run starts from page 1's cursor; a repeated line isn't added twice.
        let later = Ctx::system(now + MIN_GAP_NS);
        let due = due_items(&s.conn, &later).unwrap();
        assert_eq!(due[0].cursor.as_deref(), Some("CURSOR-1"));
        let p2 = parse_sync(200, SYNC_PAGE_2.as_bytes()).unwrap();
        let got = apply(&s.conn, &later, "ITEM-1", &[p1.clone(), p2]).unwrap();
        assert_eq!((got.added, got.already), (1, 3));
        assert!(notes(&s.conn).unwrap().is_empty());
        let lines = bank::list_lines(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            &LineFilter {
                limit: 50,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.source == Source::Plaid));
        // Not due again within the hour; due again after it.
        assert!(due_items(&s.conn, &Ctx::system(now + MIN_GAP_NS + 1))
            .unwrap()
            .is_empty());
        assert_eq!(
            due_items(&s.conn, &Ctx::system(now + 2 * MIN_GAP_NS + 1))
                .unwrap()
                .len(),
            1
        );
        // Removing the bank stops the feed; the lines stay.
        assert!(remove_item(&s.conn, &ctx(ACCOUNTANT), "ITEM-1", true).is_err());
        let (svc, token) = token_for_removal(&s.conn, &ctx(ADMIN), "ITEM-1").unwrap();
        assert_eq!(
            (svc.as_str(), token.as_str()),
            ("plaid-sandbox", "access-1")
        );
        remove_item(&s.conn, &ctx(ADMIN), "ITEM-1", false).unwrap();
        assert!(feeds::list(&s.conn, &ctx(ACCOUNTANT), s.company_a)
            .unwrap()
            .is_empty());
        assert_eq!(
            bank::list_lines(
                &s.conn,
                &ctx(ACCOUNTANT),
                s.company_a,
                &LineFilter {
                    limit: 50,
                    ..Default::default()
                }
            )
            .unwrap()
            .len(),
            3
        );
    }
}
