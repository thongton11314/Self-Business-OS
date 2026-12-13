//! Bank feed accounts tied to a company (#195; security review #48).
//!
//! Every account SimpleFIN or Plaid sees belongs to at most one company. A
//! company's accountants see only its accounts in the feed picker and can link
//! only those. An account no one has assigned shows only to the owner and admins
//! (`integrations.manage`), on their list of feed accounts, where they give it
//! to a company. An account linked to a bank account can't move to another
//! company until it's unlinked.
//!
//! SimpleFIN's accounts are cached here too, so the picker doesn't spend
//! SimpleFIN's daily requests ([`spend_simplefin`]): Bridge asks for 24 requests
//! a day or fewer and disables tokens that go well past it.

use crate::access::{self, cap};
use crate::feeds::Provider;
use crate::{audit, integrations, simplefin, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// SimpleFIN requests allowed per UTC day (Bridge's limit).
pub const SIMPLEFIN_DAILY_REQUESTS: i64 = 24;
/// A replicated call is one request from every node of the subnet.
pub const REPLICATED_REQUESTS: i64 = 7;
/// The picker's cached SimpleFIN list is refreshed when older than this.
pub const CACHE_NS: u64 = 12 * 3600 * 1_000_000_000;

/// An account a provider sees, and the company it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedAccount {
    pub provider: Provider,
    pub id: String,
    pub name: String,
    pub institution: String,
    pub currency: String,
    pub balance_cents: Option<i64>,
    pub legal_entity_id: Option<i64>,
    /// The bank account it fills, if linked.
    pub bank_account_id: Option<i64>,
}

/// The company an account belongs to, if assigned.
pub fn company_of(conn: &Connection, provider: Provider, id: &str) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT legal_entity_id FROM feed_account
             WHERE provider = ?1 AND provider_account_id = ?2",
            (provider.key(), id),
            |r| r.get::<_, Option<i64>>(0),
        )
        .optional()?
        .flatten())
}

/// True when a company's picker shows this account: it belongs to that company.
pub fn pickable(conn: &Connection, entity: i64, provider: Provider, id: &str) -> CoreResult<bool> {
    Ok(company_of(conn, provider, id)? == Some(entity))
}

/// Checks a link: the account must belong to the bank account's company.
pub fn check_link(conn: &Connection, entity: i64, provider: Provider, id: &str) -> CoreResult<()> {
    match company_of(conn, provider, id)? {
        Some(e) if e == entity => Ok(()),
        Some(_) => Err(CoreError::Denied(
            "that feed account belongs to another company".into(),
        )),
        None => Err(CoreError::Denied(
            "ask the owner or an admin to give this feed account to the company first (Admin, Integrations)".into(),
        )),
    }
}

fn is_company(conn: &Connection, id: i64) -> CoreResult<bool> {
    Ok(conn
        .query_row(
            "SELECT kind = 'legal_entity' AND status = 'active' FROM node WHERE id = ?1",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false))
}

fn known(conn: &Connection, provider: Provider, id: &str) -> CoreResult<Option<String>> {
    let cached: Option<String> = conn
        .query_row(
            "SELECT name FROM feed_account WHERE provider = ?1 AND provider_account_id = ?2",
            (provider.key(), id),
            |r| r.get(0),
        )
        .optional()?;
    if cached.is_some() || provider == Provider::SimpleFin {
        return Ok(cached);
    }
    Ok(conn
        .query_row(
            "SELECT name FROM plaid_account WHERE account_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

fn set_company(
    conn: &Connection,
    ctx: &Ctx,
    provider: Provider,
    id: &str,
    name: &str,
    entity: Option<i64>,
) -> CoreResult<()> {
    let name: String = name.trim().chars().take(120).collect();
    conn.execute(
        "INSERT INTO feed_account (provider, provider_account_id, name, seen_at_ns,
             legal_entity_id, assigned_by, assigned_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?4)
         ON CONFLICT (provider, provider_account_id) DO UPDATE SET legal_entity_id = ?5,
             assigned_by = ?6, assigned_at_ns = ?4",
        rusqlite::params![
            provider.key(),
            id,
            name,
            ctx.now_ns as i64,
            entity,
            &ctx.actor
        ],
    )?;
    let mut ev = audit::Event::ok("bank.feed.assign")
        .record(&format!("feed_account:{}|{id}", provider.key()))
        .after(entity.map(|e| e.to_string()).unwrap_or_default().as_bytes());
    if let Some(e) = entity {
        ev = ev.node(e);
    }
    audit::record(conn, ctx, &ev)?;
    Ok(())
}

/// Gives a feed account to a company, or takes it back (`None`). Owner and
/// admins. Refused while it fills a bank account of another company.
pub fn assign(
    conn: &Connection,
    ctx: &Ctx,
    provider: Provider,
    id: &str,
    entity: Option<i64>,
) -> CoreResult<()> {
    integrations::guard(conn, ctx)?;
    let Some(name) = known(conn, provider, id)? else {
        return Err(CoreError::NotFound("that feed account".into()));
    };
    if let Some(e) = entity {
        if !is_company(conn, e)? {
            return Err(CoreError::Invalid("pick a company".into()));
        }
    }
    let linked_to: Option<i64> = conn
        .query_row(
            "SELECT b.legal_entity_id FROM bank_feed f JOIN bank_account b ON b.id = f.bank_account_id
             WHERE f.provider = ?1 AND f.provider_account_id = ?2",
            (provider.key(), id),
            |r| r.get(0),
        )
        .optional()?;
    if linked_to.is_some_and(|l| Some(l) != entity) {
        return Err(CoreError::Invalid(
            "that feed account fills a bank account: unlink it there first".into(),
        ));
    }
    set_company(conn, ctx, provider, id, &name, entity)
}

/// Every feed account either provider sees, with its company (owner and admins).
pub fn all(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<FeedAccount>> {
    integrations::guard(conn, ctx)?;
    let mut out: Vec<FeedAccount> = Vec::new();
    {
        let mut s = conn.prepare_cached(
            "SELECT a.provider_account_id, a.name, a.institution, a.currency, a.balance_cents,
                    a.legal_entity_id, f.bank_account_id
             FROM feed_account a
             LEFT JOIN bank_feed f ON f.provider = a.provider
                                  AND f.provider_account_id = a.provider_account_id
             WHERE a.provider = 'simplefin' ORDER BY a.institution, a.name",
        )?;
        let rows = s.query_map([], |r| {
            Ok(FeedAccount {
                provider: Provider::SimpleFin,
                id: r.get(0)?,
                name: r.get(1)?,
                institution: r.get(2)?,
                currency: r.get(3)?,
                balance_cents: r.get(4)?,
                legal_entity_id: r.get(5)?,
                bank_account_id: r.get(6)?,
            })
        })?;
        for r in rows {
            out.push(r?);
        }
    }
    let mut s = conn.prepare_cached(
        "SELECT p.account_id, p.name, p.mask, i.institution, p.currency, p.balance_cents,
                a.legal_entity_id, f.bank_account_id
         FROM plaid_account p JOIN plaid_item i ON i.item_id = p.item_id
         LEFT JOIN feed_account a ON a.provider = 'plaid' AND a.provider_account_id = p.account_id
         LEFT JOIN bank_feed f ON f.provider = 'plaid' AND f.provider_account_id = p.account_id
         ORDER BY i.institution, p.name",
    )?;
    let rows = s.query_map([], |r| {
        let name: String = r.get(1)?;
        let mask: String = r.get(2)?;
        Ok(FeedAccount {
            provider: Provider::Plaid,
            id: r.get(0)?,
            name: if mask.is_empty() {
                name
            } else {
                format!("{name} ending {mask}")
            },
            institution: r.get(3)?,
            currency: r.get(4)?,
            balance_cents: r.get(5)?,
            legal_entity_id: r.get(6)?,
            bank_account_id: r.get(7)?,
        })
    })?;
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Keeps SimpleFIN's account list for the picker (system, after a call).
pub fn remember_simplefin(
    conn: &Connection,
    now_ns: u64,
    accounts: &[simplefin::Account],
) -> CoreResult<()> {
    for a in accounts {
        let id = a.id.trim();
        if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
            continue;
        }
        let clip = |s: &str| s.trim().chars().take(120).collect::<String>();
        conn.execute(
            "INSERT INTO feed_account (provider, provider_account_id, name, institution, currency,
                 balance_cents, seen_at_ns)
             VALUES ('simplefin', ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (provider, provider_account_id) DO UPDATE SET name = ?2,
                 institution = ?3, currency = ?4, balance_cents = ?5, seen_at_ns = ?6",
            rusqlite::params![
                id,
                clip(&a.name),
                clip(&a.institution),
                clip(&a.currency),
                a.balance_cents,
                now_ns as i64
            ],
        )?;
    }
    Ok(())
}

/// True when the cached SimpleFIN list is missing or older than [`CACHE_NS`].
pub fn simplefin_cache_stale(conn: &Connection, now_ns: u64) -> CoreResult<bool> {
    let newest: Option<i64> = conn.query_row(
        "SELECT MAX(seen_at_ns) FROM feed_account WHERE provider = 'simplefin' AND name != ''",
        [],
        |r| r.get(0),
    )?;
    Ok(newest.is_none_or(|t| now_ns.saturating_sub(t as u64) > CACHE_NS))
}

/// The cached SimpleFIN accounts a company's picker shows (`bank.operate`).
pub fn simplefin_picker(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
) -> CoreResult<Vec<simplefin::Account>> {
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    let mut s = conn.prepare_cached(
        "SELECT provider_account_id, name, institution, currency, balance_cents
         FROM feed_account
         WHERE provider = 'simplefin' AND legal_entity_id = ?1
         ORDER BY institution, name",
    )?;
    let rows = s.query_map([entity], |r| {
        Ok(simplefin::Account {
            id: r.get(0)?,
            name: r.get(1)?,
            institution: r.get(2)?,
            currency: r.get(3)?,
            balance_cents: r.get(4)?,
            transactions: Vec::new(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Counts `requests` SimpleFIN requests against today's budget (UTC), or refuses
/// when they'd go past it: the call then waits for tomorrow. Call it before the
/// request goes out, in the same transaction as anything it decides.
pub fn spend_simplefin(conn: &Connection, now_ns: u64, requests: i64) -> CoreResult<()> {
    let day = (now_ns / 1_000_000_000 / 86_400) as i64;
    let used: i64 = conn
        .query_row(
            "SELECT used FROM simplefin_budget WHERE day = ?1",
            [day],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    if used + requests > SIMPLEFIN_DAILY_REQUESTS {
        return Err(CoreError::Invalid(
            "SimpleFIN's requests for today are used up; it reads again tomorrow".into(),
        ));
    }
    conn.execute(
        "INSERT INTO simplefin_budget (day, used) VALUES (?1, ?2)
         ON CONFLICT (day) DO UPDATE SET used = used + ?2",
        (day, requests),
    )?;
    conn.execute("DELETE FROM simplefin_budget WHERE day < ?1", [day - 7])?;
    Ok(())
}

#[cfg(test)]
mod tests;
