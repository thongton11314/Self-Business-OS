//! Loans (#74 part 3; design doc "Insights and growth tools", decision 0013,
//! mockup board 17): money the business owes today, with rate and payment
//! changes by date. Owner only (`finance.plan`): admins are not bankers.
//! Business OS never makes payments; forecasts and what-if read these later.

use crate::access::{self, cap};
use crate::{audit, ledger, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const MAX_TEXT_LEN: usize = 120;

/// Rate and payment from `effective_on`. No payment means interest only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms {
    pub effective_on: String,
    /// Yearly rate in basis points (7.5% = 750).
    pub rate_bp: i32,
    pub payment_cents: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loan {
    pub id: Option<i64>,
    pub name: String,
    pub lender: String,
    pub balance_cents: i64,
    /// Lines of credit: the most that can be drawn.
    pub credit_limit_cents: Option<i64>,
    pub variable_rate: bool,
    pub ends_on: Option<String>,
    pub pays_for: String,
    pub archived: bool,
    /// Oldest first.
    pub terms: Vec<Terms>,
}

pub(crate) fn root_for_plan(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    access::authorize(conn, ctx, cap::FINANCE_PLAN, root)?;
    Ok(root)
}

fn text(t: &str, what: &str, required: bool) -> CoreResult<String> {
    let t = t.trim();
    if (required && t.is_empty())
        || t.chars().count() > MAX_TEXT_LEN
        || t.chars().any(char::is_control)
    {
        return Err(CoreError::Invalid(format!(
            "{what} is {}up to {MAX_TEXT_LEN} characters",
            if required { "1 to " } else { "" }
        )));
    }
    Ok(t.to_string())
}

fn amount(c: i64, what: &str) -> CoreResult<i64> {
    if !(0..=ledger::MAX_LINE_CENTS).contains(&c) {
        return Err(CoreError::Invalid(format!(
            "{what} is $0 to $1,000,000,000"
        )));
    }
    Ok(c)
}

fn check_terms(t: &Terms) -> CoreResult<()> {
    ledger::period_of(&t.effective_on)?;
    if !(0..=10_000).contains(&t.rate_bp) {
        return Err(CoreError::Invalid("a rate is 0% to 100% a year".into()));
    }
    if let Some(p) = t.payment_cents {
        amount(p, "a payment")?;
    }
    Ok(())
}

fn terms_of(conn: &Connection, loan: i64) -> CoreResult<Vec<Terms>> {
    let mut stmt = conn.prepare_cached(
        "SELECT effective_on, rate_bp, payment_cents FROM loan_terms
         WHERE loan_id = ?1 ORDER BY effective_on",
    )?;
    let rows = stmt.query_map([loan], |r| {
        Ok(Terms {
            effective_on: r.get(0)?,
            rate_bp: r.get(1)?,
            payment_cents: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn loans(conn: &Connection, id: Option<i64>) -> CoreResult<Vec<Loan>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, lender, balance_cents, credit_limit_cents, variable_rate, ends_on,
                pays_for, archived
         FROM loan WHERE ?1 IS NULL OR id = ?1 ORDER BY archived, lower(name)",
    )?;
    let rows = stmt
        .query_map([id], |r| {
            Ok(Loan {
                id: Some(r.get(0)?),
                name: r.get(1)?,
                lender: r.get(2)?,
                balance_cents: r.get(3)?,
                credit_limit_cents: r.get(4)?,
                variable_rate: r.get(5)?,
                ends_on: r.get(6)?,
                pays_for: r.get(7)?,
                archived: r.get(8)?,
                terms: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|mut l| {
            l.terms = terms_of(conn, l.id.unwrap_or_default())?;
            Ok(l)
        })
        .collect()
}

fn one(conn: &Connection, id: i64) -> CoreResult<Loan> {
    loans(conn, Some(id))?
        .pop()
        .ok_or_else(|| CoreError::NotFound(format!("loan {id}")))
}

/// Every loan with its dated terms, archived ones included. Owner only.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Loan>> {
    root_for_plan(conn, ctx)?;
    loans(conn, None)
}

/// Adds a loan (`id: None`, with its first terms in `terms`) or changes its
/// details; terms of an existing loan change with `set_terms`. Returns its id.
pub fn save(conn: &Connection, ctx: &Ctx, l: &Loan) -> CoreResult<i64> {
    let root = root_for_plan(conn, ctx)?;
    let name = text(&l.name, "a loan name", true)?;
    let lender = text(&l.lender, "the lender", true)?;
    let pays_for = text(&l.pays_for, "what it pays for", false)?;
    let balance = amount(l.balance_cents, "the balance")?;
    let limit = l
        .credit_limit_cents
        .map(|c| amount(c, "the credit limit"))
        .transpose()?;
    if let Some(c) = limit {
        if balance > c {
            return Err(CoreError::Invalid(
                "the balance is above the credit limit".into(),
            ));
        }
    }
    if let Some(d) = &l.ends_on {
        ledger::period_of(d)?;
    }
    let before = match l.id {
        Some(id) => Some(format!("{:?}", one(conn, id)?)),
        None => None,
    };
    let id = match l.id {
        None => {
            let first = l.terms.first().ok_or_else(|| {
                CoreError::Invalid("a new loan needs its rate and payment".into())
            })?;
            check_terms(first)?;
            conn.execute(
                "INSERT INTO loan (name, lender, balance_cents, credit_limit_cents, variable_rate,
                     ends_on, pays_for, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    name,
                    lender,
                    balance,
                    limit,
                    l.variable_rate,
                    l.ends_on,
                    pays_for,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            let id = conn.last_insert_rowid();
            insert_terms(conn, ctx, id, first)?;
            id
        }
        Some(id) => {
            conn.execute(
                "UPDATE loan SET name = ?1, lender = ?2, balance_cents = ?3, credit_limit_cents = ?4,
                     variable_rate = ?5, ends_on = ?6, pays_for = ?7, updated_by = ?8,
                     updated_at_ns = ?9
                 WHERE id = ?10",
                rusqlite::params![
                    name,
                    lender,
                    balance,
                    limit,
                    l.variable_rate,
                    l.ends_on,
                    pays_for,
                    &ctx.actor,
                    ctx.now_ns as i64,
                    id
                ],
            )?;
            id
        }
    };
    let mut e = audit::Event::ok("loan.save")
        .node(root)
        .record(&format!("loan:{id}"));
    let after = format!("{:?}", one(conn, id)?);
    e = e.after(after.as_bytes());
    if let Some(b) = &before {
        e = e.before(b.as_bytes());
    }
    audit::record(conn, ctx, &e)?;
    Ok(id)
}

fn insert_terms(conn: &Connection, ctx: &Ctx, loan: i64, t: &Terms) -> CoreResult<()> {
    conn.execute(
        "INSERT INTO loan_terms (loan_id, effective_on, rate_bp, payment_cents, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (loan_id, effective_on) DO UPDATE
             SET rate_bp = ?3, payment_cents = ?4, updated_by = ?5, updated_at_ns = ?6",
        rusqlite::params![
            loan,
            t.effective_on,
            t.rate_bp,
            t.payment_cents,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    Ok(())
}

/// Sets the rate and payment from a date on (for example when a variable rate
/// moves). The same date replaces that day's terms.
pub fn set_terms(conn: &Connection, ctx: &Ctx, loan: i64, t: &Terms) -> CoreResult<()> {
    let root = root_for_plan(conn, ctx)?;
    check_terms(t)?;
    let before = one(conn, loan)?;
    if before.archived {
        return Err(CoreError::Invalid("that loan is archived".into()));
    }
    insert_terms(conn, ctx, loan, t)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("loan.terms")
            .node(root)
            .record(&format!("loan:{loan}"))
            .before(format!("{:?}", before.terms).as_bytes())
            .after(format!("{t:?}").as_bytes()),
    )?;
    Ok(())
}

/// Archives (paid off or replaced) or restores a loan. Nothing is deleted.
pub fn set_archived(conn: &Connection, ctx: &Ctx, loan: i64, archived: bool) -> CoreResult<()> {
    let root = root_for_plan(conn, ctx)?;
    let found: Option<i64> = conn
        .query_row("SELECT id FROM loan WHERE id = ?1", [loan], |r| r.get(0))
        .optional()?;
    found.ok_or_else(|| CoreError::NotFound(format!("loan {loan}")))?;
    conn.execute(
        "UPDATE loan SET archived = ?2, updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1",
        (loan, archived, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if archived {
            "loan.archive"
        } else {
            "loan.restore"
        })
        .node(root)
        .record(&format!("loan:{loan}")),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    pub(crate) fn sba() -> Loan {
        Loan {
            id: None,
            name: "SBA 7(a) loan".into(),
            lender: "Live Oak Bank".into(),
            balance_cents: 21_200_000,
            credit_limit_cents: None,
            variable_rate: true,
            ends_on: Some("2034-08-01".into()),
            pays_for: "Portland location".into(),
            archived: false,
            terms: vec![Terms {
                effective_on: "2026-01-01".into(),
                rate_bp: 1_025,
                payment_cents: Some(378_000),
            }],
        }
    }

    #[test]
    fn owner_adds_a_loan_and_moves_its_rate() {
        let s = sample();
        let o = ctx(OWNER);
        let id = save(&s.conn, &o, &sba()).unwrap();
        set_terms(
            &s.conn,
            &o,
            id,
            &Terms {
                effective_on: "2026-07-01".into(),
                rate_bp: 975,
                payment_cents: Some(370_000),
            },
        )
        .unwrap();
        let all = list(&s.conn, &o).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].terms.len(), 2);
        assert_eq!(all[0].terms[1].rate_bp, 975);
        set_archived(&s.conn, &o, id, true).unwrap();
        assert!(list(&s.conn, &o).unwrap()[0].archived);
    }

    #[test]
    fn everyone_but_the_owner_and_global_admins_is_denied() {
        let s = sample();
        assert!(list(&s.conn, &ctx(ADMIN)).is_ok(), "Global Admin (0088)");
        for who in [CONTROLLER, ACCOUNTANT, HR, MANAGER, STAFF, CPA, STRANGER] {
            assert!(
                matches!(list(&s.conn, &ctx(who)), Err(CoreError::Denied(_))),
                "{who}"
            );
            assert!(
                matches!(save(&s.conn, &ctx(who), &sba()), Err(CoreError::Denied(_))),
                "{who}"
            );
        }
    }

    #[test]
    fn values_are_checked() {
        let s = sample();
        let o = ctx(OWNER);
        let mut l = sba();
        l.terms.clear();
        assert!(save(&s.conn, &o, &l).is_err(), "a new loan needs terms");
        let mut l = sba();
        l.credit_limit_cents = Some(100);
        assert!(save(&s.conn, &o, &l).is_err(), "balance over the limit");
        let mut l = sba();
        l.terms[0].rate_bp = 20_000;
        assert!(save(&s.conn, &o, &l).is_err());
        let mut l = sba();
        l.lender = " ".into();
        assert!(save(&s.conn, &o, &l).is_err());
    }
}
