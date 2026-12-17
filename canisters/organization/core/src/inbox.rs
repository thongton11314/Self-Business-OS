//! The bank inbox in plain words (#638, decision 0084, board 121): for each
//! line waiting for a decision, what it most likely is and why, so an owner can
//! confirm it without knowing the books; "Confirm sure matches" for the lines
//! with exactly one exact candidate; and the lines that were filed by
//! themselves (rules), each with Undo.
//!
//! Nothing here files a line by a new route: confirming calls
//! `matching::match_line` or `matching::categorize`, so every check (who may
//! file, the second person for imported lines, locked months) and every audit
//! event stays the same.

use std::collections::HashMap;

use rusqlite::{params, Connection};

use crate::access::{self, cap};
use crate::audit;
use crate::bank::{BankLine, LineStatus, Source};
use crate::error::{CoreError, CoreResult};
use crate::matching::{self, Candidate, Part, Target};
use crate::Ctx;

/// At most this many lines per call (one inbox page, #509).
pub const MAX_LINES: usize = 50;
/// Lines filed the same way, newest first, before the inbox suggests the same.
const HISTORY_AGREE: usize = 2;
/// How far back to look for lines filed the same way.
const HISTORY_SCAN: i64 = 500;

/// Why the inbox thinks a line is what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The only open bill (or vendor credit) for exactly this amount.
    Bill,
    /// The only open invoice for exactly this amount.
    Invoice,
    /// A location's card sales of one day add up to this deposit.
    CardDeposit,
    /// A cash deposit bag for exactly this amount.
    CashBag,
    /// A check in the check register for this amount.
    Check,
    /// A posted journal already moved the bank account by this amount.
    Journal,
    /// The last lines like this were filed to the same account and place.
    History { lines: u32 },
    /// One close match (#639): a fee or small difference to book with it, or
    /// card days that add up together. Not sure enough for the bulk confirm.
    Close { difference_cents: i64 },
    /// More than one thing matches the amount; the owner picks.
    Several { candidates: u32 },
    /// Nothing open matches; the owner chooses what it was.
    Nothing,
}

impl Reason {
    /// One exact candidate: safe for "Confirm sure matches".
    pub fn is_sure(&self) -> bool {
        matches!(
            self,
            Reason::Bill
                | Reason::Invoice
                | Reason::CardDeposit
                | Reason::CashBag
                | Reason::Check
                | Reason::Journal
        )
    }
}

/// The inbox's best guess for one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guess {
    pub line_id: i64,
    pub reason: Reason,
    /// What it probably is ("Bill from Glossworks", "6100 Supplies at Plano").
    pub label: String,
    /// The candidate's date (bill, invoice, sales day, check written), if any.
    pub date: Option<String>,
    /// For a sure match: what Confirm matches.
    pub target: Option<Target>,
    /// For a guess from history: where Confirm files it.
    pub account_id: Option<i64>,
    pub unit_id: Option<i64>,
    /// For a close match: what Confirm matches and the difference it books.
    pub close: Option<matching::Close>,
}

/// A line the system filed by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoFiled {
    pub line: BankLine,
    /// Where it went ("6100 Supplies").
    pub label: String,
    /// The rule that filed it: its text and id.
    pub rule: Option<(i64, String)>,
    pub at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DoneByItself {
    pub lines: Vec<AutoFiled>,
    /// Filed by itself in the last 7 days.
    pub this_week: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SureOutcome {
    pub matched: Vec<i64>,
    /// Lines left in the inbox, with why (not sure, or refused).
    pub left: Vec<(i64, String)>,
}

/// Upper-case words of two or more letters, first three: "Amazon Mktplace
/// Pmts*2K4" and "AMAZON MKTPLACE PMTS 99" read the same.
fn payee_key(description: &str) -> String {
    description
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| w.chars().count() >= 2)
        .take(3)
        .map(str::to_uppercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where the company's recently categorized lines went, newest first, by
/// payee key: (account, place, label).
type History = HashMap<String, Vec<(i64, i64, String)>>;

fn history(conn: &Connection, entity: i64) -> CoreResult<History> {
    let mut stmt = conn.prepare_cached(
        "SELECT l.description, m.ref_id, jl.unit_id, a2.code || ' ' || a2.name, n.name
         FROM bank_line l
         JOIN bank_account a ON a.id = l.bank_account_id
         JOIN bank_match m ON m.bank_line_id = l.id AND m.kind = 'category'
         JOIN account a2 ON a2.id = m.ref_id
         JOIN journal_line jl ON jl.journal_id = m.journal_id AND jl.account_id = m.ref_id
         JOIN node n ON n.id = jl.unit_id
         WHERE a.legal_entity_id = ?1 AND l.status = 'categorized'
         GROUP BY l.id
         ORDER BY l.posted_on DESC, l.id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![entity, HISTORY_SCAN], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = History::new();
    for row in rows {
        let (desc, account, unit, account_name, place) = row?;
        let key = payee_key(&desc);
        if key.is_empty() {
            continue;
        }
        out.entry(key)
            .or_default()
            .push((account, unit, format!("{account_name} at {place}")));
    }
    Ok(out)
}

fn from_candidate(line_id: i64, c: Candidate, is_check: bool) -> Guess {
    let reason = match &c.target {
        Target::Bill(_) => Reason::Bill,
        Target::Invoice(_) => Reason::Invoice,
        Target::SalesDeposit { .. } => Reason::CardDeposit,
        Target::CashBag(_) => Reason::CashBag,
        Target::Journal(_) if is_check => Reason::Check,
        Target::Journal(_) => Reason::Journal,
    };
    Guess {
        line_id,
        reason,
        label: c.label,
        date: Some(c.date),
        target: Some(c.target),
        account_id: None,
        unit_id: None,
        close: None,
    }
}

fn guess_one(
    conn: &Connection,
    line_id: i64,
    h: &matching::Head,
    hist: &History,
) -> CoreResult<Guess> {
    let mut found = matching::suggestions(conn, h)?;
    let nothing = |reason| Guess {
        line_id,
        reason,
        label: String::new(),
        date: None,
        target: None,
        account_id: None,
        unit_id: None,
        close: None,
    };
    if found.len() == 1 {
        let checks = matching::check_candidates(conn, h)?;
        let c = found.remove(0);
        let is_check = checks.iter().any(|k| k.target == c.target);
        return Ok(from_candidate(line_id, c, is_check));
    }
    if found.len() > 1 {
        return Ok(nothing(Reason::Several {
            candidates: found.len() as u32,
        }));
    }
    let mut close = matching::close_offers(conn, h)?;
    if close.len() == 1 {
        let c = close.remove(0);
        return Ok(Guess {
            line_id,
            reason: Reason::Close {
                difference_cents: c.difference_cents,
            },
            label: c.label.clone(),
            date: Some(c.date.clone()),
            target: None,
            account_id: c.account_id,
            unit_id: c.unit_id,
            close: Some(c),
        });
    }
    if close.len() > 1 {
        return Ok(nothing(Reason::Several {
            candidates: close.len() as u32,
        }));
    }
    if let Some(past) = hist.get(&payee_key(&h.line.description)) {
        let first = &past[0];
        let agree = past
            .iter()
            .take_while(|p| p.0 == first.0 && p.1 == first.1)
            .count();
        if agree >= HISTORY_AGREE {
            return Ok(Guess {
                line_id,
                reason: Reason::History {
                    lines: agree as u32,
                },
                label: first.2.clone(),
                date: None,
                target: None,
                account_id: Some(first.0),
                unit_id: Some(first.1),
                close: None,
            });
        }
    }
    Ok(nothing(Reason::Nothing))
}

/// The best guess for each new line asked about, in the order asked. Lines
/// that are no longer new are left out (someone filed them meanwhile).
pub fn guesses(conn: &Connection, ctx: &Ctx, line_ids: &[i64]) -> CoreResult<Vec<Guess>> {
    if line_ids.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "ask about up to {MAX_LINES} lines at a time"
        )));
    }
    let mut histories: HashMap<i64, History> = HashMap::new();
    let mut out = Vec::with_capacity(line_ids.len());
    for &id in line_ids {
        let h = matching::head(conn, id)?;
        if !access::allows(conn, ctx, cap::BANK_OPERATE, h.entity) {
            return Err(CoreError::Denied(
                "you don't file this company's bank lines".into(),
            ));
        }
        if h.line.status != LineStatus::New {
            continue;
        }
        let hist = match histories.entry(h.entity) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(history(conn, h.entity)?),
        };
        out.push(guess_one(conn, id, &h, hist)?);
    }
    Ok(out)
}

/// Matches each line that has exactly one exact candidate, worked out again
/// here (never taken from the caller), through the normal per-line match, so
/// each is checked and audited on its own. Lines with several or close
/// candidates, guesses from history, and lines the match refuses stay.
pub fn confirm_sure(conn: &Connection, ctx: &Ctx, line_ids: &[i64]) -> CoreResult<SureOutcome> {
    if line_ids.is_empty() || line_ids.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "confirm 1 to {MAX_LINES} lines at a time"
        )));
    }
    let mut out = SureOutcome::default();
    let empty = History::new();
    for &id in line_ids {
        let h = matching::head(conn, id)?;
        access::authorize(conn, ctx, cap::BANK_READ, h.entity)?;
        if h.line.status != LineStatus::New {
            out.left.push((id, "already filed".into()));
            continue;
        }
        let g = guess_one(conn, id, &h, &empty)?;
        let Some(target) = g.target.filter(|_| g.reason.is_sure()) else {
            out.left.push((id, "not sure".into()));
            continue;
        };
        conn.execute_batch("SAVEPOINT bank_sure_line")?;
        let part = Part {
            target,
            amount_cents: h.line.amount_cents.abs(),
        };
        match matching::match_line(conn, ctx, id, &[part]) {
            Ok(()) => {
                conn.execute_batch("RELEASE bank_sure_line")?;
                out.matched.push(id);
            }
            Err(e) => {
                conn.execute_batch("ROLLBACK TO bank_sure_line; RELEASE bank_sure_line")?;
                out.left.push((id, e.to_string()));
            }
        }
    }
    if out.matched.is_empty() && !out.left.is_empty() {
        // Nothing went through: say why the first one stayed, so a caller who
        // may not file at all sees the real reason.
        if let Some((_, why)) = out
            .left
            .iter()
            .find(|(_, w)| w != "not sure" && w != "already filed")
        {
            return Err(CoreError::Denied(why.clone()));
        }
    }
    Ok(out)
}

/// The newest lines the system filed by itself (rules), for the "Done by
/// itself" tab, and how many in the last 7 days.
pub fn done_by_itself(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    limit: u32,
) -> CoreResult<DoneByItself> {
    access::authorize(conn, ctx, cap::BANK_READ, entity)?;
    let limit = limit.clamp(1, MAX_LINES as u32);
    let mut stmt = conn.prepare_cached(
        "SELECT l.id, l.bank_account_id, l.posted_on, l.amount_cents, l.description, l.source,
                l.status, coalesce(a2.code || ' ' || a2.name, ''), r.id, r.contains, m.created_at_ns
         FROM bank_match m
         JOIN bank_line l ON l.id = m.bank_line_id
         JOIN bank_account a ON a.id = l.bank_account_id
         LEFT JOIN account a2 ON m.kind = 'category' AND a2.id = m.ref_id
         LEFT JOIN bank_rule r ON r.id = m.rule_id
         WHERE a.legal_entity_id = ?1 AND m.created_by = ?2 AND l.status != 'new'
         GROUP BY l.id
         ORDER BY m.created_at_ns DESC, l.id DESC LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![entity, audit::SYSTEM_ACTOR, limit], |r| {
        Ok(AutoFiled {
            line: BankLine {
                id: r.get(0)?,
                bank_account_id: r.get(1)?,
                posted_on: r.get(2)?,
                amount_cents: r.get(3)?,
                description: r.get(4)?,
                source: Source::from_key(&r.get::<_, String>(5)?),
                status: LineStatus::from_key(&r.get::<_, String>(6)?),
            },
            label: r.get(7)?,
            rule: match (r.get::<_, Option<i64>>(8)?, r.get::<_, Option<String>>(9)?) {
                (Some(id), Some(text)) => Some((id, text)),
                _ => None,
            },
            at_ns: r.get::<_, i64>(10)? as u64,
        })
    })?;
    let lines = rows.collect::<Result<_, _>>()?;
    let week_ago = ctx.now_ns.saturating_sub(7 * 86_400_000_000_000) as i64;
    let this_week: u32 = conn.query_row(
        "SELECT COUNT(DISTINCT m.bank_line_id) FROM bank_match m
         JOIN bank_line l ON l.id = m.bank_line_id
         JOIN bank_account a ON a.id = l.bank_account_id
         WHERE a.legal_entity_id = ?1 AND m.created_by = ?2 AND l.status != 'new'
           AND m.created_at_ns >= ?3",
        params![entity, audit::SYSTEM_ACTOR, week_ago],
        |r| r.get(0),
    )?;
    Ok(DoneByItself { lines, this_week })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, ImportRow, UnitFrom};
    use crate::bills::{self, BillInput, Kind, Line, Vendor};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, CPA, MANAGER, NOW};
    use crate::matching::account_code;
    use crate::matching::{Direction, Rule};

    fn code(s: &Sample, c: &str) -> i64 {
        account_code(&s.conn, s.company_a, c).unwrap()
    }

    fn bank_account(s: &Sample) -> i64 {
        crate::bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating".into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
                kind: AccountKind::Checking,
                ledger_account_id: code(s, "1000"),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap()
    }

    fn line(s: &Sample, acct: i64, date: &str, cents: i64, desc: &str) -> i64 {
        crate::bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: date.into(),
                amount_cents: cents,
                description: desc.into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .unwrap();
        s.conn.last_insert_rowid()
    }

    fn expense(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn posted_bill(s: &Sample, cents: i64, r: &str) -> i64 {
        let v = bills::save_vendor(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Vendor {
                id: None,
                legal_entity_id: s.company_a,
                name: format!("Vendor {r}"),
                email: None,
                terms_days: 30,
                archived: false,
            },
        )
        .unwrap();
        let b = bills::create(
            &s.conn,
            &ctx(ACCOUNTANT),
            &BillInput {
                legal_entity_id: s.company_a,
                vendor_id: v,
                kind: Kind::Bill,
                vendor_ref: Some(r.into()),
                bill_date: "2026-12-01".into(),
                due_date: None,
                unit_id: s.location_1,
                memo: None,
                file_id: None,
                lines: vec![Line {
                    account_id: expense(s),
                    amount_cents: cents,
                    memo: None,
                }],
            },
        )
        .unwrap();
        bills::submit(&s.conn, &ctx(ACCOUNTANT), b.id).unwrap();
        bills::approve(&s.conn, &ctx(MANAGER), b.id).unwrap();
        b.id
    }

    fn status(s: &Sample, id: i64) -> String {
        s.conn
            .query_row("SELECT status FROM bank_line WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap()
    }

    #[test]
    fn payee_keys_ignore_numbers_and_case() {
        assert_eq!(
            payee_key("Amazon Mktplace Pmts*2K4"),
            "AMAZON MKTPLACE PMTS"
        );
        assert_eq!(
            payee_key("AMAZON MKTPLACE PMTS 99812"),
            "AMAZON MKTPLACE PMTS"
        );
        assert_eq!(payee_key("12345"), "");
    }

    #[test]
    fn each_line_says_what_it_probably_is_and_why() {
        let s = sample();
        let acct = bank_account(&s);
        let a = ctx(ACCOUNTANT);
        let bill = posted_bill(&s, 11_262, "GW-1");
        let one = line(&s, acct, "2026-12-10", -11_262, "GLOSSWORKS ACH");
        // Two open bills of the same amount: the owner picks.
        posted_bill(&s, 5_000, "A");
        posted_bill(&s, 5_000, "B");
        let two = line(&s, acct, "2026-12-10", -5_000, "SOMEONE");
        let none = line(&s, acct, "2026-12-10", 24_000, "VENMO CASHOUT 5521");
        let g = guesses(&s.conn, &a, &[one, two, none]).unwrap();
        assert_eq!(g[0].reason, Reason::Bill);
        assert_eq!(g[0].target, Some(Target::Bill(bill)));
        assert!(g[0].reason.is_sure());
        assert_eq!(g[1].reason, Reason::Several { candidates: 2 });
        assert_eq!(g[2].reason, Reason::Nothing);
        assert!(!g[1].reason.is_sure() && !g[2].reason.is_sure());
        // Read-only people don't get guesses.
        assert!(guesses(&s.conn, &ctx(CPA), &[one]).is_err());
    }

    #[test]
    fn two_lines_filed_the_same_way_suggest_the_third() {
        let s = sample();
        let acct = bank_account(&s);
        let a = ctx(ACCOUNTANT);
        let supplies = expense(&s);
        for (d, desc) in [
            ("2026-12-01", "AMAZON MKTPLACE PMTS 111"),
            ("2026-12-05", "Amazon Mktplace Pmts 222"),
        ] {
            let id = line(&s, acct, d, -1_000, desc);
            matching::categorize(&s.conn, &a, id, supplies, Some(s.location_2), "").unwrap();
        }
        let third = line(&s, acct, "2026-12-09", -8_641, "AMAZON MKTPLACE PMTS 333");
        let g = guesses(&s.conn, &a, &[third]).unwrap();
        assert_eq!(g[0].reason, Reason::History { lines: 2 });
        assert_eq!(
            (g[0].account_id, g[0].unit_id),
            (Some(supplies), Some(s.location_2))
        );
        assert!(g[0].label.contains("at "));
        // Not sure enough for the bulk confirm.
        let out = confirm_sure(&s.conn, &a, &[third]).unwrap();
        assert!(out.matched.is_empty());
        assert_eq!(status(&s, third), "new");
        // Once filed elsewhere, the latest disagrees: no guess.
        let other = line(&s, acct, "2026-12-10", -500, "AMAZON MKTPLACE PMTS 444");
        matching::categorize(&s.conn, &a, other, supplies, Some(s.location_1), "").unwrap();
        let g = guesses(&s.conn, &a, &[third]).unwrap();
        assert_eq!(g[0].reason, Reason::Nothing);
    }

    #[test]
    fn confirm_sure_matches_only_lines_with_one_exact_candidate_each_audited() {
        let s = sample();
        let acct = bank_account(&s);
        let a = ctx(ACCOUNTANT);
        let b1 = posted_bill(&s, 11_000, "S1");
        let b2 = posted_bill(&s, 22_000, "S2");
        posted_bill(&s, 5_000, "A");
        posted_bill(&s, 5_000, "B");
        let sure1 = line(&s, acct, "2026-12-10", -11_000, "ONE");
        let sure2 = line(&s, acct, "2026-12-10", -22_000, "TWO");
        let several = line(&s, acct, "2026-12-10", -5_000, "SEVERAL");
        let nothing = line(&s, acct, "2026-12-10", -777, "NOTHING");
        let out = confirm_sure(&s.conn, &a, &[sure1, sure2, several, nothing]).unwrap();
        assert_eq!(out.matched, vec![sure1, sure2]);
        assert_eq!(out.left.len(), 2);
        assert_eq!(status(&s, sure1), "matched");
        assert_eq!(status(&s, several), "new");
        assert_eq!(status(&s, nothing), "new");
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'bank.match' AND record IN (?1, ?2)",
                (format!("bank_line:{sure1}"), format!("bank_line:{sure2}")),
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 2, "each match audited on its own");
        let _ = (b1, b2);
        // A line matched meanwhile stays, with why.
        let again = confirm_sure(&s.conn, &a, &[sure1]).unwrap();
        assert_eq!(again.left[0].1, "already filed");
        // Someone who can't file gets the real reason.
        let fresh = posted_bill(&s, 33_000, "S3");
        let l = line(&s, acct, "2026-12-10", -33_000, "THREE");
        assert!(confirm_sure(&s.conn, &ctx(CPA), &[l]).is_err());
        assert_eq!(status(&s, l), "new");
        let _ = fresh;
    }

    #[test]
    fn lines_a_rule_filed_are_done_by_itself_and_can_be_undone() {
        let s = sample();
        let acct = bank_account(&s);
        let a = ctx(ACCOUNTANT);
        let rule = Rule {
            id: None,
            legal_entity_id: s.company_a,
            bank_account_id: None,
            contains: "comcast".into(),
            direction: Direction::Out,
            account_id: expense(&s),
            unit_id: None,
            archived: false,
            lines_matched: 0,
            approved: false,
            for_difference: false,
        };
        let rule_id = matching::save_rule(&s.conn, &a, &rule).unwrap();
        let hit = line(&s, acct, "2026-12-08", -12_000, "COMCAST CABLE");
        let mine = line(&s, acct, "2026-12-08", -3_000, "Hardware store");
        matching::categorize(&s.conn, &a, mine, expense(&s), None, "").unwrap();
        matching::apply_rules(&s.conn, &Ctx::system(NOW), acct).unwrap();
        let d = done_by_itself(&s.conn, &a, s.company_a, 50).unwrap();
        assert_eq!(d.lines.len(), 1, "only what the system filed");
        assert_eq!(d.lines[0].line.id, hit);
        assert_eq!(d.lines[0].rule, Some((rule_id, "comcast".into())));
        assert_eq!(d.this_week, 1);
        assert!(
            done_by_itself(&s.conn, &ctx(CPA), s.company_a, 50).is_ok(),
            "readers see it"
        );
        matching::undo(&s.conn, &a, hit).unwrap();
        assert!(done_by_itself(&s.conn, &a, s.company_a, 50)
            .unwrap()
            .lines
            .is_empty());
    }
}
