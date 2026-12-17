//! Bank feeds (#88; decision 0020 #2, design doc "Bank connections"): provider
//! accounts linked to bank accounts, the read window, and lines landing in the
//! bank inbox once each.
//!
//! SimpleFIN is read 3 times a day (Bridge asks for 24 requests a day or fewer, and
//! a replicated read is one request per node) with one request for every account, over a window that starts 5 days before the end
//! of the previous one, so late-posting lines aren't missed. Lines are stored by
//! the provider's transaction id per bank account, so an interrupted or repeated
//! read adds nothing twice. Linking an account reads its last 30 days on the next
//! run. Only accountants and the owner link accounts (`bank.operate`).

use crate::access::{self, cap};
use crate::bank::{self, ImportRow, Source};
use crate::simplefin::{self, Account};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    SimpleFin,
    Plaid,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Provider::SimpleFin => "simplefin",
            Provider::Plaid => "plaid",
        }
    }
    fn from_key(k: &str) -> Self {
        if k == "plaid" {
            Provider::Plaid
        } else {
            Provider::SimpleFin
        }
    }
    fn source(self) -> Source {
        match self {
            Provider::SimpleFin => Source::SimpleFin,
            Provider::Plaid => Source::Plaid,
        }
    }
}

/// A bank account's feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    pub bank_account_id: i64,
    pub provider: Provider,
    pub provider_account_id: String,
    pub provider_name: String,
    pub lines_added: u64,
}

/// How a provider's reads are going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub last_run_ns: Option<u64>,
    pub last_error: Option<String>,
    /// The provider's messages for the user (shown as they are, as Bridge asks).
    pub notes: Vec<String>,
}

fn entity_of(conn: &Connection, bank_account: i64) -> CoreResult<i64> {
    Ok(bank::account(conn, bank_account)?.legal_entity_id)
}

/// Links a provider account to a bank account (replacing an earlier link) and
/// makes the next run read its last 30 days.
pub fn link(
    conn: &Connection,
    ctx: &Ctx,
    bank_account: i64,
    provider: Provider,
    provider_account_id: &str,
    provider_name: &str,
) -> CoreResult<()> {
    let a = bank::account(conn, bank_account)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, a.legal_entity_id)?;
    if a.archived {
        return Err(CoreError::Invalid("that bank account is archived".into()));
    }
    let pid = provider_account_id.trim();
    if pid.is_empty() || pid.len() > 200 || pid.chars().any(char::is_control) {
        return Err(CoreError::Invalid("pick the feed's account".into()));
    }
    let taken: Option<i64> = conn
        .query_row(
            "SELECT bank_account_id FROM bank_feed WHERE provider = ?1 AND provider_account_id = ?2",
            (provider.key(), pid),
            |r| r.get(0),
        )
        .optional()?;
    if taken.is_some_and(|t| t != bank_account) {
        return Err(CoreError::Invalid(
            "that feed account already fills another bank account".into(),
        ));
    }
    if provider == Provider::Plaid && !crate::plaid::account_exists(conn, pid)? {
        return Err(CoreError::Invalid("pick the feed's account".into()));
    }
    // The feed account must belong to this company (#195).
    crate::feed_accounts::check_link(conn, a.legal_entity_id, provider, pid)?;
    let name: String = provider_name.trim().chars().take(120).collect();
    conn.execute(
        "INSERT INTO bank_feed (bank_account_id, provider, provider_account_id, provider_name,
             linked_by, linked_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (bank_account_id) DO UPDATE SET provider = ?2, provider_account_id = ?3,
             provider_name = ?4, linked_by = ?5, linked_at_ns = ?6",
        rusqlite::params![
            bank_account,
            provider.key(),
            pid,
            name,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    if provider == Provider::Plaid {
        // Plaid reads by cursor: the item reads its history again for this account.
        crate::plaid::reread(conn, pid)?;
    } else {
        let back = (ctx.now_ns / 1_000_000_000) as i64 - simplefin::FIRST_READ_DAYS * DAY;
        conn.execute(
            "INSERT INTO feed_state (provider, next_start_secs, window_days) VALUES (?1, ?2, ?3)
         ON CONFLICT (provider) DO UPDATE SET next_start_secs = MIN(next_start_secs, ?2)",
            (provider.key(), back, simplefin::DEFAULT_WINDOW_DAYS),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.feed.link")
            .node(a.legal_entity_id)
            .record(&format!("bank_account:{bank_account}"))
            .after(format!("{}|{pid}", provider.key()).as_bytes()),
    )?;
    Ok(())
}

/// Stops a bank account's feed. Lines already in the inbox stay.
pub fn unlink(conn: &Connection, ctx: &Ctx, bank_account: i64) -> CoreResult<()> {
    let entity = entity_of(conn, bank_account)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    let n = conn.execute(
        "DELETE FROM bank_feed WHERE bank_account_id = ?1",
        [bank_account],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound("that account has no feed".into()));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.feed.unlink")
            .node(entity)
            .record(&format!("bank_account:{bank_account}")),
    )?;
    Ok(())
}

/// Feeds of a company's bank accounts (`bank.read`).
pub fn list(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Feed>> {
    access::authorize(conn, ctx, cap::BANK_READ, entity)?;
    let mut stmt = conn.prepare_cached(
        "SELECT f.bank_account_id, f.provider, f.provider_account_id, f.provider_name, f.lines_added
         FROM bank_feed f JOIN bank_account a ON a.id = f.bank_account_id
         WHERE a.legal_entity_id = ?1 ORDER BY f.bank_account_id",
    )?;
    let rows = stmt.query_map([entity], |r| {
        Ok(Feed {
            bank_account_id: r.get(0)?,
            provider: Provider::from_key(&r.get::<_, String>(1)?),
            provider_account_id: r.get(2)?,
            provider_name: r.get(3)?,
            lines_added: r.get::<_, i64>(4)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// How a provider's reads are going (anyone who may see a bank account).
pub fn state(conn: &Connection, provider: Provider) -> CoreResult<State> {
    let row: Option<(Option<i64>, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT last_run_ns, last_error, notes FROM feed_state WHERE provider = ?1",
            [provider.key()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row
        .map(|(run, err, notes)| State {
            last_run_ns: run.map(|n| n as u64),
            last_error: err,
            notes: notes
                .map(|n| n.lines().map(String::from).collect())
                .unwrap_or_default(),
        })
        .unwrap_or_default())
}

/// True when any bank account reads from this provider (the timer's check).
pub fn any_linked(conn: &Connection, provider: Provider) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bank_feed f JOIN bank_account a ON a.id = f.bank_account_id
                       WHERE f.provider = ?1 AND a.archived = 0)",
        [provider.key()],
        |r| r.get(0),
    )?)
}

/// The window the next read covers, in Unix seconds: (start, end).
pub fn next_window(conn: &Connection, provider: Provider, now_ns: u64) -> CoreResult<(i64, i64)> {
    let now = (now_ns / 1_000_000_000) as i64;
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT next_start_secs, window_days FROM feed_state WHERE provider = ?1",
            [provider.key()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (start, days) = row.unwrap_or((
        now - simplefin::FIRST_READ_DAYS * DAY,
        simplefin::DEFAULT_WINDOW_DAYS,
    ));
    let start = start.max(now - simplefin::MAX_WINDOW_DAYS * DAY + DAY);
    let days = days.clamp(1, simplefin::MAX_WINDOW_DAYS);
    Ok((start, (start + days * DAY).min(now)))
}

/// What one read stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: u32,
    pub already: u32,
    pub skipped: u32,
}

/// Stores a read's lines for the linked accounts and moves the window on. System
/// only, in one transaction: a read that fails to store moves nothing.
pub fn apply(
    conn: &Connection,
    ctx: &Ctx,
    provider: Provider,
    window: (i64, i64),
    accounts: &[Account],
    notes: &[String],
) -> CoreResult<Applied> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(
            "only the system stores feed reads".into(),
        ));
    }
    let mut out = Applied::default();
    for a in accounts {
        let linked: Option<(i64, String)> = conn
            .query_row(
                "SELECT f.bank_account_id, n.time_zone FROM bank_feed f
                 JOIN bank_account b ON b.id = f.bank_account_id
                 JOIN node n ON n.id = b.legal_entity_id
                 WHERE f.provider = ?1 AND f.provider_account_id = ?2 AND b.archived = 0",
                (provider.key(), &a.id),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((bank_account, tz)) = linked else {
            continue;
        };
        if !a.currency.is_empty() && a.currency != "USD" {
            continue;
        }
        let mut added = 0;
        for t in &a.transactions {
            if t.amount_cents == 0 || t.posted_secs <= 0 {
                continue;
            }
            let row = ImportRow {
                posted_on: localtime::local_date(t.posted_secs as u64 * 1_000_000_000, &tz),
                amount_cents: t.amount_cents,
                description: if t.description.trim().is_empty() {
                    "Bank line".into()
                } else {
                    t.description.clone()
                },
                provider_id: Some(t.id.clone()),
                occurrence: 1,
            };
            // A line the inbox can't hold (a date outside the books' range, an
            // amount too large) is left out rather than stopping the read.
            match bank::insert_line(conn, ctx, bank_account, &row, provider.source(), None) {
                Ok(true) => added += 1,
                Ok(false) => out.already += 1,
                Err(CoreError::Invalid(_)) => out.skipped += 1,
                Err(e) => return Err(e),
            }
        }
        if added > 0 {
            conn.execute(
                "UPDATE bank_feed SET lines_added = lines_added + ?2 WHERE bank_account_id = ?1",
                (bank_account, added as i64),
            )?;
            // New lines go through the company's bank rules, as an imported file does (#89).
            crate::matching::apply_rules(conn, ctx, bank_account)?;
        }
        out.added += added;
    }
    let next = (window.1 - simplefin::OVERLAP_DAYS * DAY).max(window.0);
    conn.execute(
        "INSERT INTO feed_state (provider, next_start_secs, window_days, last_run_ns, last_error, notes)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5)
         ON CONFLICT (provider) DO UPDATE SET next_start_secs = ?2, last_run_ns = ?4,
             last_error = NULL, notes = ?5",
        rusqlite::params![
            provider.key(),
            next,
            simplefin::DEFAULT_WINDOW_DAYS,
            ctx.now_ns as i64,
            (!notes.is_empty()).then(|| notes.join("\n"))
        ],
    )?;
    if out.added > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.feed.read")
                .record(&format!("feed:{}", provider.key()))
                .after(format!("added={} already={}", out.added, out.already).as_bytes()),
        )?;
    }
    Ok(out)
}

/// Records a failed read; the window stays, so the next run tries it again. A
/// reply too large for one call halves the window.
pub fn fail(
    conn: &Connection,
    ctx: &Ctx,
    provider: Provider,
    error: &str,
    too_large: bool,
) -> CoreResult<()> {
    let msg: String = error.chars().take(200).collect();
    conn.execute(
        "INSERT INTO feed_state (provider, next_start_secs, window_days, last_run_ns, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (provider) DO UPDATE SET last_run_ns = ?4, last_error = ?5,
             window_days = CASE WHEN ?6 THEN MAX(1, window_days / 2) ELSE window_days END",
        rusqlite::params![
            provider.key(),
            (ctx.now_ns / 1_000_000_000) as i64 - simplefin::FIRST_READ_DAYS * DAY,
            simplefin::DEFAULT_WINDOW_DAYS,
            ctx.now_ns as i64,
            msg,
            too_large
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, LineFilter, UnitFrom};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER, NOW, STAFF};
    use crate::simplefin::fixtures::ACCOUNTS;

    fn account(s: &Sample, name: &str) -> i64 {
        // SimpleFIN's accounts are known and belong to company A (#195).
        let (seen, _) = simplefin::parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
        crate::feed_accounts::remember_simplefin(&s.conn, NOW, &seen).unwrap();
        for a in &seen {
            crate::feed_accounts::assign(
                &s.conn,
                &ctx(crate::fixture::OWNER),
                Provider::SimpleFin,
                &a.id,
                Some(s.company_a),
            )
            .unwrap();
        }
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
                name: name.into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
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

    fn sys(now: u64) -> Ctx {
        Ctx::system(now)
    }

    #[test]
    fn an_interrupted_read_resumes_without_duplicates() {
        let s = sample();
        let acct = account(&s, "Operating");
        assert!(!any_linked(&s.conn, Provider::SimpleFin).unwrap());
        assert!(link(
            &s.conn,
            &ctx(STAFF),
            acct,
            Provider::SimpleFin,
            "ACT-1",
            "Business checking"
        )
        .is_err());
        // May 10, 2026: the first window starts 30 days back and covers 14 days.
        let now = 1_778_425_200 * 1_000_000_000u64;
        let accountant = Ctx {
            now_ns: now,
            ..ctx(ACCOUNTANT)
        };
        link(
            &s.conn,
            &accountant,
            acct,
            Provider::SimpleFin,
            "ACT-1",
            "Business checking",
        )
        .unwrap();
        assert!(any_linked(&s.conn, Provider::SimpleFin).unwrap());
        let w = next_window(&s.conn, Provider::SimpleFin, now).unwrap();
        assert_eq!(w.1 - w.0, 14 * DAY);
        assert_eq!(w.0, 1_778_425_200 - 30 * DAY);
        let (accounts, notes) = simplefin::parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();

        // A read that fails to store (here: rolled back) moves nothing.
        {
            let tx = s.conn.unchecked_transaction().unwrap();
            apply(&tx, &sys(now), Provider::SimpleFin, w, &accounts, &notes).unwrap();
            drop(tx);
        }
        assert_eq!(next_window(&s.conn, Provider::SimpleFin, now).unwrap(), w);
        // The next run reads the same window and stores each line once.
        let a = apply(
            &s.conn,
            &sys(now),
            Provider::SimpleFin,
            w,
            &accounts,
            &notes,
        )
        .unwrap();
        assert_eq!((a.added, a.already), (2, 0), "pending lines are left out");
        let again = apply(
            &s.conn,
            &sys(now),
            Provider::SimpleFin,
            w,
            &accounts,
            &notes,
        )
        .unwrap();
        assert_eq!((again.added, again.already), (0, 2));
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
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.source == Source::SimpleFin));
        // The window moves on with 5 days of overlap; Bridge's message is kept.
        let next = next_window(&s.conn, Provider::SimpleFin, now).unwrap();
        assert_eq!(next.0, w.1 - 5 * DAY);
        let st = state(&s.conn, Provider::SimpleFin).unwrap();
        assert_eq!(
            st.notes,
            vec!["Sample Bank needs you to sign in again".to_string()]
        );
        assert_eq!(
            list(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap()[0].lines_added,
            2
        );
        // Unlinked accounts (ACT-2) add nothing; managers can't see feeds.
        assert!(list(&s.conn, &ctx(MANAGER), s.company_a).is_err());
    }

    #[test]
    fn feed_lines_go_through_bank_rules() {
        use crate::bank::LineStatus;
        use crate::matching::{save_rule, Direction, Rule};
        let s = sample();
        let acct = account(&s, "Operating");
        let now = 1_778_425_200 * 1_000_000_000u64;
        let accountant = Ctx {
            now_ns: now,
            ..ctx(ACCOUNTANT)
        };
        link(
            &s.conn,
            &accountant,
            acct,
            Provider::SimpleFin,
            "ACT-1",
            "Business checking",
        )
        .unwrap();
        let expense: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        save_rule(
            &s.conn,
            &accountant,
            &Rule {
                id: None,
                legal_entity_id: s.company_a,
                bank_account_id: None,
                contains: "supply".into(),
                direction: Direction::Out,
                account_id: expense,
                unit_id: None,
                archived: false,
                lines_matched: 0,
                approved: false,
                for_difference: false,
            },
        )
        .unwrap();
        let w = next_window(&s.conn, Provider::SimpleFin, now).unwrap();
        let (accounts, notes) = simplefin::parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
        apply(
            &s.conn,
            &sys(now),
            Provider::SimpleFin,
            w,
            &accounts,
            &notes,
        )
        .unwrap();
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
        let status = |d: &str| lines.iter().find(|l| l.description == d).unwrap().status;
        assert_eq!(status("Supply store"), LineStatus::Categorized);
        assert_eq!(status("Square deposit"), LineStatus::New);
    }

    #[test]
    fn failures_keep_the_window_and_large_replies_shrink_it() {
        let s = sample();
        let acct = account(&s, "Operating");
        link(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            Provider::SimpleFin,
            "ACT-1",
            "",
        )
        .unwrap();
        let w = next_window(&s.conn, Provider::SimpleFin, NOW).unwrap();
        fail(
            &s.conn,
            &sys(NOW),
            Provider::SimpleFin,
            "SimpleFIN answered 500",
            false,
        )
        .unwrap();
        assert_eq!(next_window(&s.conn, Provider::SimpleFin, NOW).unwrap(), w);
        assert_eq!(
            state(&s.conn, Provider::SimpleFin)
                .unwrap()
                .last_error
                .as_deref(),
            Some("SimpleFIN answered 500")
        );
        fail(&s.conn, &sys(NOW), Provider::SimpleFin, "too large", true).unwrap();
        let small = next_window(&s.conn, Provider::SimpleFin, NOW).unwrap();
        assert_eq!(small.1 - small.0, 7 * DAY);
        // One feed account fills one bank account.
        let other = account(&s, "Payroll");
        assert!(link(
            &s.conn,
            &ctx(ACCOUNTANT),
            other,
            Provider::SimpleFin,
            "ACT-1",
            ""
        )
        .is_err());
        unlink(&s.conn, &ctx(ACCOUNTANT), acct).unwrap();
        assert!(!any_linked(&s.conn, Provider::SimpleFin).unwrap());
        assert!(apply(&s.conn, &ctx(ACCOUNTANT), Provider::SimpleFin, w, &[], &[]).is_err());
    }
}
