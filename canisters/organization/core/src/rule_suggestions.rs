//! Suggested bank rules (#303; board 30, decision 0036).
//!
//! When at least 3 bank lines whose descriptions start with the same words
//! were filed by hand to the same account and place, in the same direction,
//! within 90 days, the Rules tab offers a rule for them. Accepting saves it as
//! if typed (so it waits for a second person's approval like any rule);
//! dismissing hides that suggestion for good. At most 10 show, newest first.
//!
//! Descriptions are compared by their leading words: lowercased, up to the
//! first word with a digit (store numbers, dates, references), at most two
//! words. A suggestion an active rule already covers isn't offered.

use std::collections::HashMap;

use rusqlite::Connection;

use crate::access::{self, cap};
use crate::matching::{self, Direction, Rule};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};

pub const MIN_LINES: usize = 3;
pub const WINDOW_DAYS: i64 = 90;
pub const MAX_SHOWN: usize = 10;

/// Leading words, direction, account and place.
type Key = (String, &'static str, i64, i64);
/// Lines, latest date, the descriptions.
type Group = (u32, String, Vec<String>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub legal_entity_id: i64,
    /// Lowercase text the rule would look for.
    pub contains: String,
    pub direction: Direction,
    pub account_id: i64,
    pub unit_id: i64,
    /// Lines filed this way in the window.
    pub lines: u32,
    /// The latest of them.
    pub last_on: String,
}

/// The leading words of a description: lowercased, stopping at the first word
/// with a digit, at most two words, at least 4 letters. None when too short.
pub fn leading_words(description: &str) -> Option<String> {
    let lower = description.to_lowercase();
    let words: Vec<&str> = lower
        .split_whitespace()
        .take_while(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(2)
        .collect();
    let key = words.join(" ");
    let letters = key.chars().filter(|c| c.is_alphabetic()).count();
    // The rule must be found in the description as typed, so the words have
    // to sit next to each other with one space between them.
    (letters >= 4 && key.chars().count() <= 80 && lower.contains(&key)).then_some(key)
}

fn today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

/// The company's suggestions, newest first. Needs `bank.operate`.
pub fn list(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Suggestion>> {
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    let since = localtime::add_days(&today(conn, ctx.now_ns)?, -WINDOW_DAYS)
        .ok_or_else(|| CoreError::Invalid("bad date".into()))?;
    // Lines filed by hand (no rule) to one account, with the place from the
    // journal line on that account.
    let rows: Vec<(String, i64, i64, i64, String)> = conn
        .prepare_cached(
            "SELECT l.description, l.amount_cents, m.ref_id, jl.unit_id, l.posted_on
             FROM bank_line l
             JOIN bank_account a ON a.id = l.bank_account_id
             JOIN bank_match m ON m.bank_line_id = l.id AND m.kind = 'category' AND m.rule_id IS NULL
             JOIN journal_line jl ON jl.journal_id = m.journal_id AND jl.account_id = m.ref_id
             WHERE a.legal_entity_id = ?1 AND l.status = 'categorized' AND l.posted_on >= ?2
             GROUP BY l.id
             ORDER BY l.posted_on DESC
             LIMIT 5000",
        )?
        .query_map(rusqlite::params![entity, since], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut groups: HashMap<Key, Group> = HashMap::new();
    for (desc, amount, account, unit, on) in rows {
        let Some(key) = leading_words(&desc) else {
            continue;
        };
        let dir = if amount < 0 {
            Direction::Out
        } else {
            Direction::In
        };
        let g = groups
            .entry((key, dir.key(), account, unit))
            .or_insert((0, on.clone(), vec![]));
        g.0 += 1;
        if on > g.1 {
            g.1 = on;
        }
        g.2.push(desc.to_lowercase());
    }
    let rules = matching::rules(conn, ctx, entity)?;
    let dismissed: Vec<(String, String, i64, i64)> = conn
        .prepare_cached(
            "SELECT contains, direction, account_id, unit_id FROM bank_rule_dismissal
             WHERE legal_entity_id = ?1",
        )?
        .query_map([entity], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out: Vec<Suggestion> = groups
        .into_iter()
        .filter(|(_, (n, _, _))| *n as usize >= MIN_LINES)
        .filter(|((key, dir, account, unit), _)| {
            !dismissed.contains(&(key.clone(), dir.to_string(), *account, *unit))
        })
        .filter(|((_, dir, _, _), (_, _, descs))| {
            let d = Direction::from_key(dir);
            // An active rule that would already file these lines.
            !rules.iter().any(|r| {
                !r.archived
                    && (r.direction == Direction::Any || r.direction == d)
                    && descs.iter().all(|t| t.contains(&r.contains))
            })
        })
        .map(|((key, dir, account, unit), (n, last, _))| Suggestion {
            legal_entity_id: entity,
            contains: key,
            direction: Direction::from_key(dir),
            account_id: account,
            unit_id: unit,
            lines: n,
            last_on: last,
        })
        .collect();
    out.sort_by(|a, b| b.last_on.cmp(&a.last_on).then(a.contains.cmp(&b.contains)));
    out.truncate(MAX_SHOWN);
    Ok(out)
}

fn find(conn: &Connection, ctx: &Ctx, s: &Suggestion) -> CoreResult<Suggestion> {
    list(conn, ctx, s.legal_entity_id)?
        .into_iter()
        .find(|x| {
            x.contains == s.contains
                && x.direction == s.direction
                && x.account_id == s.account_id
                && x.unit_id == s.unit_id
        })
        .ok_or_else(|| CoreError::NotFound("that suggestion is no longer offered".into()))
}

/// Saves the suggested rule as if typed: it waits for another person's approval
/// before it files lines from imported files. Returns the rule id.
pub fn accept(conn: &Connection, ctx: &Ctx, s: &Suggestion) -> CoreResult<i64> {
    let s = find(conn, ctx, s)?;
    let id = matching::save_rule(
        conn,
        ctx,
        &Rule {
            id: None,
            legal_entity_id: s.legal_entity_id,
            bank_account_id: None,
            contains: s.contains.clone(),
            direction: s.direction,
            account_id: s.account_id,
            unit_id: Some(s.unit_id),
            archived: false,
            lines_matched: 0,
            approved: false,
            for_difference: false,
        },
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.rule_suggested_accepted")
            .node(s.legal_entity_id)
            .record(&format!("bank_rule:{id}")),
    )?;
    Ok(id)
}

/// Hides a suggestion for good.
pub fn dismiss(conn: &Connection, ctx: &Ctx, s: &Suggestion) -> CoreResult<()> {
    let s = find(conn, ctx, s)?;
    conn.execute(
        "INSERT OR IGNORE INTO bank_rule_dismissal (legal_entity_id, contains, direction,
             account_id, unit_id, dismissed_by, dismissed_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            s.legal_entity_id,
            &s.contains,
            s.direction.key(),
            s.account_id,
            s.unit_id,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.rule_suggestion_dismissed")
            .node(s.legal_entity_id)
            .after(format!("{}|{}|{}", s.contains, s.account_id, s.unit_id).as_bytes()),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{self, AccountInput, AccountKind, ImportRow, Source, UnitFrom};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, CONTROLLER, MANAGER};

    fn now() -> Ctx {
        Ctx {
            now_ns: localtime::local_noon_ns("2026-12-14", "America/Chicago").unwrap(),
            ..ctx(ACCOUNTANT)
        }
    }

    fn code(s: &Sample, c: &str) -> i64 {
        crate::ledger::account_id_by_code(&s.conn, s.company_a, c).unwrap()
    }

    fn setup() -> (Sample, i64) {
        let s = sample();
        let acct = bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating".into(),
                institution: "Sample Bank".into(),
                last4: "4410".into(),
                kind: AccountKind::Checking,
                ledger_account_id: code(&s, "1000"),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap();
        (s, acct)
    }

    fn filed(s: &Sample, acct: i64, n: u32, date: &str, desc: &str, account: &str) {
        bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: date.into(),
                amount_cents: -8_999,
                description: desc.into(),
                provider_id: None,
                occurrence: n,
            },
            Source::File,
            None,
        )
        .unwrap();
        let id = s.conn.last_insert_rowid();
        matching::categorize(
            &s.conn,
            &now(),
            id,
            code(s, account),
            Some(s.location_2),
            "",
        )
        .unwrap();
    }

    fn comcast(s: &Sample, acct: i64) {
        filed(s, acct, 1, "2026-10-03", "COMCAST CABLE 8774 10/03", "6400");
        filed(s, acct, 2, "2026-11-03", "Comcast Cable 8774 11/03", "6400");
        filed(s, acct, 3, "2026-12-03", "COMCAST CABLE 8774 12/03", "6400");
    }

    #[test]
    fn leading_words_stop_at_numbers() {
        assert_eq!(
            leading_words("COMCAST CABLE 8774 12/03").as_deref(),
            Some("comcast cable")
        );
        assert_eq!(
            leading_words("SQ *BLUE BOTTLE 1234").as_deref(),
            Some("sq *blue")
        );
        assert_eq!(leading_words("ACH 12345 PAYROLL"), None);
        assert_eq!(leading_words("AB"), None);
    }

    #[test]
    fn three_lines_filed_alike_suggest_a_rule_that_waits_for_approval() {
        let (s, acct) = setup();
        comcast(&s, acct);
        let list = list(&s.conn, &now(), s.company_a).unwrap();
        assert_eq!(list.len(), 1);
        let g = &list[0];
        assert_eq!(
            (
                g.contains.as_str(),
                g.direction,
                g.account_id,
                g.unit_id,
                g.lines
            ),
            (
                "comcast cable",
                Direction::Out,
                code(&s, "6400"),
                s.location_2,
                3
            )
        );
        let id = accept(&s.conn, &now(), g).unwrap();
        let r = matching::rules(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap();
        assert_eq!((r[0].id, r[0].approved), (Some(id), false));
        // The rule covers the lines now, so the suggestion is gone.
        assert!(super::list(&s.conn, &now(), s.company_a)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_dismissed_suggestion_stays_gone() {
        let (s, acct) = setup();
        comcast(&s, acct);
        let g = list(&s.conn, &now(), s.company_a).unwrap().remove(0);
        dismiss(&s.conn, &now(), &g).unwrap();
        filed(
            &s,
            acct,
            4,
            "2026-12-10",
            "COMCAST CABLE 8774 12/10",
            "6400",
        );
        assert!(list(&s.conn, &now(), s.company_a).unwrap().is_empty());
        assert!(accept(&s.conn, &now(), &g).is_err());
    }

    #[test]
    fn different_accounts_or_old_lines_suggest_nothing() {
        let (s, acct) = setup();
        filed(&s, acct, 1, "2026-11-03", "COMCAST CABLE 1", "6400");
        filed(&s, acct, 2, "2026-11-20", "COMCAST CABLE 2", "6210");
        filed(&s, acct, 3, "2026-12-03", "COMCAST CABLE 3", "6400");
        filed(&s, acct, 4, "2026-08-01", "COMCAST CABLE 4", "6400");
        assert!(list(&s.conn, &now(), s.company_a).unwrap().is_empty());
    }

    #[test]
    fn only_people_who_file_lines_see_suggestions() {
        let (s, acct) = setup();
        comcast(&s, acct);
        let as_manager = Ctx {
            actor: MANAGER.into(),
            ..now()
        };
        assert!(matches!(
            list(&s.conn, &as_manager, s.company_a),
            Err(CoreError::Denied(_))
        ));
        let as_controller = Ctx {
            actor: CONTROLLER.into(),
            ..now()
        };
        let _ = list(&s.conn, &as_controller, s.company_a);
    }
}
