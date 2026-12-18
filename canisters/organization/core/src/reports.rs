//! Statements: P&L, balance sheet and cash flow, for a location, a company or the
//! whole organization combined, read from the running balances (design doc
//! module 11, review S4; #97). Never from journal lines, so a three-year P&L stays
//! far under the query budget (benchmarked).
//!
//! Amounts carry their natural sign: revenue, liabilities and equity as credits
//! minus debits; assets and expenses as debits minus credits. Every line keeps
//! the account ids behind it so a number drills down to its ledger lines.

use crate::access::{self, cap};
use crate::ledger::AccountType;
use crate::{CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;

/// What a report covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every company, added together, with intercompany balances and
    /// intercompany revenue and expense eliminated (#298).
    Organization,
    Company(i64),
    /// An office or location (its company's ledger, filtered by the unit).
    Unit(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ProfitAndLoss,
    BalanceSheet,
    CashFlow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    Accrual,
    /// Accrual adjusted by the change in receivables, payables, prepaids and
    /// customer deposits over the range (P&L only).
    Cash,
}

/// Where a statement line sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Revenue,
    Expense,
    /// Cash-basis adjustments to revenue and expenses.
    CashAdjustment,
    Asset,
    Liability,
    Equity,
    Operating,
    Investing,
    Financing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub section: Section,
    /// Account code, or "" for computed lines (earnings, cash adjustments).
    pub code: String,
    pub name: String,
    /// (company, account) behind the number, one per company when combined;
    /// empty for computed lines.
    pub accounts: Vec<(i64, i64)>,
    pub amount_cents: i64,
    /// (company, amount) when several companies are combined, for a column
    /// per company (#298); empty otherwise.
    pub by_entity: Vec<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub kind: Kind,
    pub basis: Basis,
    pub from_period: u32,
    pub to_period: u32,
    pub lines: Vec<Line>,
    /// Named totals: revenue, expenses, net_income; assets, liabilities, equity;
    /// operating, investing, financing, net_change, cash_start, cash_end.
    pub totals: Vec<(String, i64)>,
    /// Combined statements only (#298): what is taken out per line, matched to
    /// `lines` by section and code. `totals` are after these.
    pub eliminations: Vec<Line>,
    /// Combined balance sheet: Due from minus Due to related companies across
    /// the companies. Not zero means the companies disagree; the difference
    /// stays in the totals.
    pub intercompany_mismatch_cents: i64,
}

/// Account codes counted as cash (bank, drawers, petty cash, deposits in transit).
pub fn is_cash(code: &str) -> bool {
    ("1000".."1100").contains(&code)
}

/// Cash-flow section of a balance-sheet account, by code block (*choice*: the
/// US template's blocks; fixed assets 1500-1999 investing, long-term loans and
/// equity financing, everything else operating).
fn flow_section(t: AccountType, code: &str) -> Section {
    match t {
        AccountType::Asset if ("1500".."2000").contains(&code) => Section::Investing,
        AccountType::Liability if ("2500".."3000").contains(&code) => Section::Financing,
        AccountType::Equity => Section::Financing,
        _ => Section::Operating,
    }
}

struct Row {
    entity: i64,
    account_id: i64,
    code: String,
    name: String,
    kind: AccountType,
    /// Debits minus credits.
    net: i64,
}

/// Companies a scope covers, and the unit filter.
pub(crate) fn resolve(
    conn: &Connection,
    ctx: &Ctx,
    scope: Scope,
) -> CoreResult<(Vec<i64>, Option<i64>)> {
    match scope {
        Scope::Organization => {
            let root: i64 = conn
                .query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or_else(|| CoreError::NotFound("organization".into()))?;
            access::authorize(conn, ctx, cap::LEDGER_READ, root)?;
            let ids = conn
                .prepare_cached("SELECT id FROM node WHERE kind = 'legal_entity' ORDER BY id")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            Ok((ids, None))
        }
        Scope::Company(id) => {
            access::authorize(conn, ctx, cap::LEDGER_READ, id)?;
            let kind: Option<String> = conn
                .query_row("SELECT kind FROM node WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            if kind.as_deref() != Some("legal_entity") {
                return Err(CoreError::Invalid("pick a company".into()));
            }
            Ok((vec![id], None))
        }
        Scope::Unit(id) => {
            authorize_unit(conn, ctx, id)?;
            let le: Option<Option<i64>> = conn
                .query_row(
                    "SELECT legal_entity_id FROM node WHERE id = ?1 AND kind NOT IN ('organization', 'legal_entity')",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let entity = le
                .flatten()
                .ok_or_else(|| CoreError::Invalid("pick an office or location".into()))?;
            Ok((vec![entity], Some(id)))
        }
    }
}

/// Reports on one office or location: `reports.read` there (a location manager)
/// or `ledger.read` there or at its company.
pub fn authorize_unit(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<()> {
    if access::allows(conn, ctx, cap::REPORTS_READ, unit)
        || access::allows(conn, ctx, cap::LEDGER_READ, unit)
    {
        return Ok(());
    }
    let le: Option<Option<i64>> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [unit],
            |r| r.get(0),
        )
        .optional()?;
    match le.flatten() {
        Some(e) => access::authorize(conn, ctx, cap::LEDGER_READ, e).map(|_| ()),
        None => Err(CoreError::Denied(format!("reports.read at node {unit}"))),
    }
}

fn rows(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    from: u32,
    to: u32,
    types: &[AccountType],
) -> CoreResult<Vec<Row>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.id, a.code, a.name, a.account_type, SUM(b.debit_cents) - SUM(b.credit_cents)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id = ?1 AND b.period BETWEEN ?2 AND ?3
           AND (?4 IS NULL OR b.unit_id = ?4)
         GROUP BY a.id",
    )?;
    let mut out = Vec::new();
    for &e in entities {
        let got = stmt.query_map((e, from, to, unit), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for g in got {
            let (account_id, code, name, t, net) = g?;
            let Some(kind) = AccountType::from_key(&t) else {
                continue;
            };
            if types.contains(&kind) {
                out.push(Row {
                    entity: e,
                    account_id,
                    code,
                    name,
                    kind,
                    net,
                });
            }
        }
    }
    Ok(out)
}

fn natural(kind: AccountType, net: i64) -> i64 {
    match kind {
        AccountType::Asset | AccountType::Expense => net,
        _ => -net,
    }
}

fn section_of(kind: AccountType) -> Section {
    match kind {
        AccountType::Asset => Section::Asset,
        AccountType::Liability => Section::Liability,
        AccountType::Equity => Section::Equity,
        AccountType::Revenue => Section::Revenue,
        AccountType::Expense => Section::Expense,
    }
}

/// Adds rows into lines per (section, code), so combined companies share a line.
fn merge(
    rows: &[Row],
    section: impl Fn(&Row) -> Section,
    amount: impl Fn(&Row) -> i64,
) -> Vec<Line> {
    let mut by: BTreeMap<(Section, String), Line> = BTreeMap::new();
    for r in rows {
        let s = section(r);
        let l = by.entry((s, r.code.clone())).or_insert_with(|| Line {
            section: s,
            code: r.code.clone(),
            name: r.name.clone(),
            accounts: Vec::new(),
            amount_cents: 0,
            by_entity: Vec::new(),
        });
        l.accounts.push((r.entity, r.account_id));
        let a = amount(r);
        l.amount_cents += a;
        match l.by_entity.iter_mut().find(|(e, _)| *e == r.entity) {
            Some((_, v)) => *v += a,
            None => l.by_entity.push((r.entity, a)),
        }
    }
    by.into_values().filter(|l| l.amount_cents != 0).collect()
}

fn computed(section: Section, name: &str, amount: i64) -> Line {
    Line {
        section,
        code: String::new(),
        name: name.into(),
        accounts: Vec::new(),
        amount_cents: amount,
        by_entity: Vec::new(),
    }
}

fn sum(lines: &[Line], s: Section) -> i64 {
    lines
        .iter()
        .filter(|l| l.section == s)
        .map(|l| l.amount_cents)
        .sum()
}

/// Net change (debits minus credits) of accounts with these codes over a range.
fn net_of(rows: &[Row], pred: impl Fn(&Row) -> bool) -> i64 {
    rows.iter().filter(|r| pred(r)).map(|r| r.net).sum()
}

pub(crate) fn first_period_of_fiscal_year(
    conn: &Connection,
    entity: i64,
    to: u32,
) -> CoreResult<u32> {
    let start: u32 = conn
        .query_row(
            "SELECT fiscal_year_start_month FROM legal_entity WHERE node_id = ?1",
            [entity],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(1);
    let (y, m) = (to / 100, to % 100);
    Ok(if m >= start {
        y * 100 + start
    } else {
        (y - 1) * 100 + start
    })
}

/// The earliest period kept: everything before a balance sheet's month.
const BEGINNING: u32 = 200_001;

/// Builds a statement. P&L and cash flow cover `from..=to`; the balance sheet is
/// as of the end of `to` (`from` is ignored).
pub fn statement(
    conn: &Connection,
    ctx: &Ctx,
    scope: Scope,
    kind: Kind,
    basis: Basis,
    from: u32,
    to: u32,
) -> CoreResult<Statement> {
    crate::period::valid_period(to)?;
    if kind != Kind::BalanceSheet {
        crate::period::valid_period(from)?;
        if from > to {
            return Err(CoreError::Invalid(
                "the start month is after the end month".into(),
            ));
        }
    }
    let (entities, unit) = resolve(conn, ctx, scope)?;
    build(conn, &entities, unit, kind, basis, from, to)
}

/// Builds a statement without an access check, for callers that checked
/// already (frozen versions are taken inside the month's sign-off).
pub(crate) fn build(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    kind: Kind,
    basis: Basis,
    from: u32,
    to: u32,
) -> CoreResult<Statement> {
    let entities = entities.to_vec();
    let (mut lines, mut totals) = match kind {
        Kind::ProfitAndLoss => pnl(conn, &entities, unit, basis, from, to)?,
        Kind::BalanceSheet => balance_sheet(conn, &entities, unit, to)?,
        Kind::CashFlow => cash_flow(conn, &entities, unit, from, to)?,
    };
    let combined = entities.len() > 1 && unit.is_none();
    if !combined {
        for l in &mut lines {
            l.by_entity.clear();
        }
    }
    let (eliminations, mismatch) = match kind {
        Kind::ProfitAndLoss if combined => (pnl_eliminations(conn, &entities, from, to)?, 0),
        Kind::BalanceSheet if combined => balance_eliminations(&lines),
        _ => (Vec::new(), 0),
    };
    for e in &eliminations {
        let name = match e.section {
            Section::Revenue => "revenue",
            Section::Expense => "expenses",
            Section::Asset => "assets",
            Section::Liability => "liabilities",
            _ => continue,
        };
        if let Some(t) = totals.iter_mut().find(|(n, _)| n == name) {
            t.1 += e.amount_cents;
        }
    }
    if kind == Kind::ProfitAndLoss && !eliminations.is_empty() {
        let get = |n: &str| totals.iter().find(|(k, _)| k == n).map_or(0, |t| t.1);
        let net = get("revenue") - get("expenses");
        if let Some(t) = totals.iter_mut().find(|(n, _)| n == "net_income") {
            t.1 = net;
        }
    }
    Ok(Statement {
        eliminations,
        intercompany_mismatch_cents: mismatch,
        kind,
        basis: if kind == Kind::ProfitAndLoss {
            basis
        } else {
            Basis::Accrual
        },
        from_period: if kind == Kind::BalanceSheet { to } else { from },
        to_period: to,
        lines,
        totals,
    })
}

type Built = (Vec<Line>, Vec<(String, i64)>);

/// Revenue and expense posted by intercompany entries (#297) over the range,
/// taken out per account code: what one company charged another is neither
/// revenue nor cost of the group.
/// Between-company lines in a P&L, per company. Driven by the partial index of
/// between-company journals: the planner otherwise picked the company's posted
/// journals (every one of them) and the organization-wide 3-year P&L went from
/// ~224M to ~870M instructions on the benchmark dataset (#449).
const PNL_ELIMINATIONS_SQL: &str =
    "SELECT a.code, a.name, a.account_type, SUM(l.debit_cents - l.credit_cents)
         FROM journal j INDEXED BY journal_partner
         JOIN journal_line l ON l.journal_id = j.id
         JOIN account a ON a.id = l.account_id
         WHERE j.partner_journal_id IS NOT NULL AND j.status = 'posted'
           AND j.legal_entity_id = ?1 AND j.period BETWEEN ?2 AND ?3
           AND a.account_type IN ('revenue', 'expense')
         GROUP BY a.code, a.account_type";

fn pnl_eliminations(
    conn: &Connection,
    entities: &[i64],
    from: u32,
    to: u32,
) -> CoreResult<Vec<Line>> {
    let mut stmt = conn.prepare_cached(PNL_ELIMINATIONS_SQL)?;
    let mut by: BTreeMap<(Section, String), Line> = BTreeMap::new();
    for &e in entities {
        let got = stmt.query_map((e, from, to), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for g in got {
            let (code, name, t, net) = g?;
            let Some(kind) = AccountType::from_key(&t) else {
                continue;
            };
            let s = section_of(kind);
            let l = by
                .entry((s, code.clone()))
                .or_insert_with(|| computed(s, &name, 0));
            l.code = code;
            l.amount_cents -= natural(kind, net);
        }
    }
    Ok(by.into_values().filter(|l| l.amount_cents != 0).collect())
}

/// Due from and Due to related companies cancel up to the smaller of the two;
/// any difference is reported, not hidden.
fn balance_eliminations(lines: &[Line]) -> (Vec<Line>, i64) {
    let amount = |s: Section, code: &str| {
        lines
            .iter()
            .find(|l| l.section == s && l.code == code)
            .map_or(0, |l| l.amount_cents)
    };
    let due_from = amount(Section::Asset, crate::intercompany::DUE_FROM);
    let due_to = amount(Section::Liability, crate::intercompany::DUE_TO);
    let out = if due_from > 0 && due_to > 0 {
        due_from.min(due_to)
    } else {
        0
    };
    let mut e = Vec::new();
    if out != 0 {
        let mut a = computed(Section::Asset, "Due from related companies", -out);
        a.code = crate::intercompany::DUE_FROM.into();
        let mut l = computed(Section::Liability, "Due to related companies", -out);
        l.code = crate::intercompany::DUE_TO.into();
        e = vec![a, l];
    }
    (e, due_from - due_to)
}

fn pnl(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    basis: Basis,
    from: u32,
    to: u32,
) -> CoreResult<Built> {
    use AccountType::*;
    let r = rows(conn, entities, unit, from, to, &[Revenue, Expense])?;
    let mut lines = merge(&r, |x| section_of(x.kind), |x| natural(x.kind, x.net));
    let mut revenue = sum(&lines, Section::Revenue);
    let mut expenses = sum(&lines, Section::Expense);
    if basis == Basis::Cash {
        let bs = rows(conn, entities, unit, from, to, &[Asset, Liability])?;
        // More owed to us means less cash collected; more deposits means more.
        let receivables = net_of(&bs, |x| x.code == "1100");
        let deposits = -net_of(&bs, |x| x.code == "2400");
        let rev_adj = deposits - receivables;
        // More owed by us means less paid; more prepaid means more paid.
        let payables = -net_of(&bs, |x| x.code == "2000" || x.code == "2010");
        let prepaid = net_of(&bs, |x| x.code == "1200");
        let exp_adj = prepaid - payables;
        if rev_adj != 0 {
            lines.push(computed(
                Section::CashAdjustment,
                "Revenue not yet collected, or collected in advance",
                rev_adj,
            ));
        }
        if exp_adj != 0 {
            lines.push(computed(
                Section::CashAdjustment,
                "Expenses not yet paid, or paid in advance",
                -exp_adj,
            ));
        }
        revenue += rev_adj;
        expenses += exp_adj;
    }
    let totals = vec![
        ("revenue".into(), revenue),
        ("expenses".into(), expenses),
        ("net_income".into(), revenue - expenses),
    ];
    Ok((lines, totals))
}

fn balance_sheet(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    to: u32,
) -> CoreResult<Built> {
    use AccountType::*;
    let r = rows(
        conn,
        entities,
        unit,
        BEGINNING,
        to,
        &[Asset, Liability, Equity],
    )?;
    let mut lines = merge(&r, |x| section_of(x.kind), |x| natural(x.kind, x.net));
    // Earnings not yet closed to retained earnings: this fiscal year, and before.
    // Each company's share too, so its column on a combined sheet balances (#741).
    let (mut this_year, mut before) = (0i64, 0i64);
    let (mut this_year_by, mut before_by) = (Vec::new(), Vec::new());
    for &e in entities {
        let fy = first_period_of_fiscal_year(conn, e, to)?;
        let pl = |a: u32, b: u32| -> CoreResult<i64> {
            if a > b {
                return Ok(0);
            }
            Ok(-rows(conn, &[e], unit, a, b, &[Revenue, Expense])?
                .iter()
                .map(|x| x.net)
                .sum::<i64>())
        };
        let (now, earlier) = (pl(fy, to)?, pl(BEGINNING, crate::period::previous(fy))?);
        this_year += now;
        before += earlier;
        if now != 0 {
            this_year_by.push((e, now));
        }
        if earlier != 0 {
            before_by.push((e, earlier));
        }
    }
    if before != 0 || !before_by.is_empty() {
        let mut l = computed(Section::Equity, "Earnings from earlier years", before);
        l.by_entity = before_by;
        lines.push(l);
    }
    if this_year != 0 || !this_year_by.is_empty() {
        let mut l = computed(Section::Equity, "Earnings this year", this_year);
        l.by_entity = this_year_by;
        lines.push(l);
    }
    let totals = vec![
        ("assets".into(), sum(&lines, Section::Asset)),
        ("liabilities".into(), sum(&lines, Section::Liability)),
        ("equity".into(), sum(&lines, Section::Equity)),
    ];
    Ok((lines, totals))
}

fn cash_flow(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    from: u32,
    to: u32,
) -> CoreResult<Built> {
    use AccountType::*;
    let pl = rows(conn, entities, unit, from, to, &[Revenue, Expense])?;
    let net_income = -pl.iter().map(|x| x.net).sum::<i64>();
    let mut net_by: Vec<(i64, i64)> = Vec::new();
    for x in &pl {
        match net_by.iter_mut().find(|(e, _)| *e == x.entity) {
            Some((_, v)) => *v -= x.net,
            None => net_by.push((x.entity, -x.net)),
        }
    }
    net_by.retain(|(_, v)| *v != 0);
    let bs = rows(conn, entities, unit, from, to, &[Asset, Liability, Equity])?;
    let non_cash: Vec<Row> = bs
        .into_iter()
        .filter(|x| !(x.kind == Asset && is_cash(&x.code)))
        .collect();
    // Indirect method: a rise in an asset uses cash; a rise in a liability or equity provides it.
    let mut net_line = computed(Section::Operating, "Net income", net_income);
    net_line.by_entity = net_by;
    let mut lines = vec![net_line];
    lines.extend(merge(
        &non_cash,
        |x| flow_section(x.kind, &x.code),
        |x| -x.net,
    ));
    let operating = sum(&lines, Section::Operating);
    let investing = sum(&lines, Section::Investing);
    let financing = sum(&lines, Section::Financing);
    let cash = |a: u32, b: u32| -> CoreResult<i64> {
        Ok(net_of(&rows(conn, entities, unit, a, b, &[Asset])?, |x| {
            is_cash(&x.code)
        }))
    };
    let cash_start = cash(BEGINNING, crate::period::previous(from))?;
    let cash_end = cash(BEGINNING, to)?;
    let totals = vec![
        ("operating".into(), operating),
        ("investing".into(), investing),
        ("financing".into(), financing),
        ("net_change".into(), operating + investing + financing),
        ("cash_start".into(), cash_start),
        ("cash_end".into(), cash_end),
    ];
    Ok((lines, totals))
}

/// A place the caller can report on, for the Reports screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportScope {
    pub scope: Scope,
    pub name: String,
}

/// Every scope the caller may open: the organization (combined) when they can
/// read it, each company they can read, and each office or location they can
/// read or report on. A location manager gets only their location.
pub fn scopes(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<ReportScope>> {
    let nodes: Vec<(i64, String, String)> = conn
        .prepare_cached("SELECT id, kind, name FROM node WHERE status = 'active' ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied("reports need a grant".into()));
    }
    let mut out = Vec::new();
    for (id, kind, name) in nodes {
        let anc = access::ancestors(conn, id)?;
        let read = access::grants_allow(&grants, cap::LEDGER_READ, &anc);
        let scope = match kind.as_str() {
            "organization" if read => Scope::Organization,
            "legal_entity" if read => Scope::Company(id),
            "organization" | "legal_entity" => continue,
            _ if read || access::grants_allow(&grants, cap::REPORTS_READ, &anc) => Scope::Unit(id),
            _ => {
                // Ledger readers at the company read its units too.
                let le: Option<i64> = conn.query_row(
                    "SELECT legal_entity_id FROM node WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )?;
                match le {
                    Some(e)
                        if access::grants_allow(
                            &grants,
                            cap::LEDGER_READ,
                            &access::ancestors(conn, e)?,
                        ) =>
                    {
                        Scope::Unit(id)
                    }
                    _ => continue,
                }
            }
        };
        out.push(ReportScope { scope, name });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;
    use crate::ledger::{approve_journal, create_journal, JournalInput, LineInput};

    /// #449: between-company lines come from the partial index, not from a
    /// scan of every posted journal of the company.
    #[test]
    fn eliminations_read_only_between_company_journals() {
        let conn = crate::test_db();
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {PNL_ELIMINATIONS_SQL}"))
            .unwrap()
            .query_map((1, 202401, 202612), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plan[0].contains("journal_partner"),
            "first step should use the between-company index: {plan:?}"
        );
    }

    fn acct(s: &Sample, entity: i64, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (entity, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Posts a two-line journal: debit `dr`, credit `cr`.
    fn post(s: &Sample, entity: i64, unit: i64, date: &str, dr: &str, cr: &str, cents: i64) {
        let line = |code: &str, d: i64, c: i64| LineInput {
            account_id: acct(s, entity, code),
            unit_id: unit,
            debit_cents: d,
            credit_cents: c,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        };
        let who = if entity == s.company_a {
            ACCOUNTANT
        } else {
            "acct-b"
        };
        let id = create_journal(
            &s.conn,
            &ctx(who),
            &JournalInput {
                legal_entity_id: entity,
                entry_date: date.into(),
                memo: String::new(),
                lines: vec![line(dr, cents, 0), line(cr, 0, cents)],
                submit: true,
            },
        )
        .unwrap();
        approve_journal(&s.conn, &ctx(OWNER), id, "").unwrap();
    }

    /// Company A: $1,000 owner money in Oct; Nov sales $500 cash and $300 on
    /// account at L1, rent $200 at L2, equipment $400. Company B: $100 sales.
    fn books() -> Sample {
        let s = sample();
        give(
            &s.conn,
            ADMIN,
            "acct-b",
            access::Role::Accountant,
            s.company_b,
            access::Mode::Operate,
        );
        let (a, b) = (s.company_a, s.company_b);
        post(&s, a, s.location_1, "2026-10-01", "1000", "3100", 100_000);
        post(&s, a, s.location_1, "2026-11-05", "1000", "4000", 50_000);
        post(&s, a, s.location_1, "2026-11-06", "1100", "4000", 30_000);
        post(&s, a, s.location_2, "2026-11-07", "6100", "1000", 20_000);
        post(&s, a, s.location_1, "2026-11-08", "1500", "1000", 40_000);
        post(&s, b, s.location_3, "2026-11-09", "1000", "4000", 10_000);
        s
    }

    fn total(st: &Statement, name: &str) -> i64 {
        st.totals.iter().find(|t| t.0 == name).unwrap().1
    }

    #[test]
    fn pnl_by_company_location_and_combined() {
        let s = books();
        let pl = |who: &str, scope| {
            statement(
                &s.conn,
                &ctx(who),
                scope,
                Kind::ProfitAndLoss,
                Basis::Accrual,
                202611,
                202611,
            )
            .unwrap()
        };
        let a = pl(CONTROLLER, Scope::Company(s.company_a));
        assert_eq!(total(&a, "revenue"), 80_000);
        assert_eq!(total(&a, "expenses"), 20_000);
        assert_eq!(total(&a, "net_income"), 60_000);
        let l1 = pl(CONTROLLER, Scope::Unit(s.location_1));
        assert_eq!(total(&l1, "net_income"), 80_000);
        let all = pl(OWNER, Scope::Organization);
        assert_eq!(total(&all, "revenue"), 90_000);
        let sales = all.lines.iter().find(|l| l.code == "4000").unwrap();
        assert_eq!(sales.accounts.len(), 2, "one account per company");
        // Empty months are fine.
        let empty = statement(
            &s.conn,
            &ctx(CPA),
            Scope::Company(s.company_a),
            Kind::ProfitAndLoss,
            Basis::Accrual,
            202601,
            202609,
        )
        .unwrap();
        assert!(empty.lines.is_empty());
        assert_eq!(total(&empty, "net_income"), 0);
    }

    #[test]
    fn cash_basis_leaves_out_sales_not_yet_collected() {
        let s = books();
        let cash = statement(
            &s.conn,
            &ctx(ACCOUNTANT),
            Scope::Company(s.company_a),
            Kind::ProfitAndLoss,
            Basis::Cash,
            202611,
            202611,
        )
        .unwrap();
        assert_eq!(total(&cash, "revenue"), 50_000);
        assert_eq!(total(&cash, "net_income"), 30_000);
    }

    #[test]
    fn the_balance_sheet_balances() {
        let s = books();
        for scope in [Scope::Company(s.company_a), Scope::Organization] {
            let bs = statement(
                &s.conn,
                &ctx(OWNER),
                scope,
                Kind::BalanceSheet,
                Basis::Accrual,
                0,
                202611,
            )
            .unwrap();
            assert_eq!(
                total(&bs, "assets"),
                total(&bs, "liabilities") + total(&bs, "equity"),
                "{scope:?}"
            );
        }
        let a = statement(
            &s.conn,
            &ctx(OWNER),
            Scope::Company(s.company_a),
            Kind::BalanceSheet,
            Basis::Accrual,
            0,
            202611,
        )
        .unwrap();
        assert_eq!(total(&a, "assets"), 160_000);
        assert!(a
            .lines
            .iter()
            .any(|l| l.name == "Earnings this year" && l.amount_cents == 60_000));
    }

    // #741: each company's column on the combined sheet balances on its own,
    // with its own earnings, and the columns add up to the combined amounts.
    #[test]
    fn each_company_column_balances_on_the_combined_sheet() {
        let s = books();
        let bs = statement(
            &s.conn,
            &ctx(OWNER),
            Scope::Organization,
            Kind::BalanceSheet,
            Basis::Accrual,
            0,
            202611,
        )
        .unwrap();
        let col = |e: i64, sec: Section| -> i64 {
            bs.lines
                .iter()
                .filter(|l| l.section == sec)
                .flat_map(|l| l.by_entity.iter())
                .filter(|(x, _)| *x == e)
                .map(|(_, v)| v)
                .sum()
        };
        for e in [s.company_a, s.company_b] {
            assert_eq!(
                col(e, Section::Asset),
                col(e, Section::Liability) + col(e, Section::Equity),
                "company {e}"
            );
        }
        let earnings = bs
            .lines
            .iter()
            .find(|l| l.name == "Earnings this year")
            .expect("earnings line");
        assert_eq!(
            earnings.by_entity.iter().find(|(e, _)| *e == s.company_a),
            Some(&(s.company_a, 60_000))
        );
        for l in &bs.lines {
            assert_eq!(
                l.by_entity.iter().map(|(_, v)| v).sum::<i64>(),
                l.amount_cents,
                "{}",
                l.name
            );
        }
    }

    #[test]
    fn the_cash_flow_explains_the_change_in_cash() {
        let s = books();
        let cf = statement(
            &s.conn,
            &ctx(OWNER),
            Scope::Company(s.company_a),
            Kind::CashFlow,
            Basis::Accrual,
            202611,
            202611,
        )
        .unwrap();
        assert_eq!(total(&cf, "cash_start"), 100_000);
        assert_eq!(total(&cf, "cash_end"), 90_000);
        assert_eq!(total(&cf, "net_change"), -10_000);
        assert_eq!(
            total(&cf, "operating"),
            30_000,
            "60,000 income less 30,000 receivable"
        );
        assert_eq!(total(&cf, "investing"), -40_000);
        let year = statement(
            &s.conn,
            &ctx(OWNER),
            Scope::Company(s.company_a),
            Kind::CashFlow,
            Basis::Accrual,
            202610,
            202611,
        )
        .unwrap();
        assert_eq!(total(&year, "financing"), 100_000);
        assert_eq!(
            total(&year, "net_change"),
            total(&year, "cash_end") - total(&year, "cash_start")
        );
    }

    #[test]
    fn a_location_manager_sees_only_their_location() {
        let s = books();
        let only: Vec<Scope> = scopes(&s.conn, &ctx(MANAGER))
            .unwrap()
            .into_iter()
            .map(|r| r.scope)
            .collect();
        assert_eq!(only, vec![Scope::Unit(s.location_1)]);
        let pl = |scope| {
            statement(
                &s.conn,
                &ctx(MANAGER),
                scope,
                Kind::ProfitAndLoss,
                Basis::Accrual,
                202611,
                202611,
            )
        };
        assert_eq!(
            total(&pl(Scope::Unit(s.location_1)).unwrap(), "revenue"),
            80_000
        );
        for other in [
            Scope::Unit(s.location_2),
            Scope::Company(s.company_a),
            Scope::Organization,
        ] {
            assert!(matches!(pl(other), Err(CoreError::Denied(_))), "{other:?}");
        }
        assert!(scopes(&s.conn, &ctx(STAFF)).unwrap().is_empty());
        // Drill-down at their location only.
        let q = crate::ledger::LedgerQuery {
            legal_entity_id: s.company_a,
            unit_id: Some(s.location_1),
            from_period: 202611,
            to_period: 202611,
            limit: 50,
            ..Default::default()
        };
        assert_eq!(
            crate::ledger::general_ledger(&s.conn, &ctx(MANAGER), &q)
                .unwrap()
                .len(),
            6
        );
        let l2 = crate::ledger::LedgerQuery {
            unit_id: Some(s.location_2),
            ..q.clone()
        };
        assert!(crate::ledger::general_ledger(&s.conn, &ctx(MANAGER), &l2).is_err());
        let all = crate::ledger::LedgerQuery { unit_id: None, ..q };
        assert!(crate::ledger::general_ledger(&s.conn, &ctx(MANAGER), &all).is_err());
        let cpa: Vec<Scope> = scopes(&s.conn, &ctx(CPA))
            .unwrap()
            .into_iter()
            .map(|r| r.scope)
            .collect();
        assert!(cpa.contains(&Scope::Company(s.company_a)) && !cpa.contains(&Scope::Organization));
        let owner: Vec<Scope> = scopes(&s.conn, &ctx(OWNER))
            .unwrap()
            .into_iter()
            .map(|r| r.scope)
            .collect();
        assert_eq!(owner[0], Scope::Organization);
    }
}
