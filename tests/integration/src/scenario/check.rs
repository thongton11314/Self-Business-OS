//! The checks after a run: the books match what the scenario did, and each
//! person sees what their role allows. The local test asserts every check; the
//! staging run (#431) prints them as its report.

use std::collections::BTreeMap;

use organization::api::*;
use organization::books_api::*;

use super::data::{self, Person};
use super::driver::{call, read, Driver};
use super::{accounts, Outcome};

/// One check and how it went.
#[derive(Clone, Debug)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

fn push(out: &mut Vec<Check>, name: String, passed: bool, detail: String) {
    out.push(Check {
        name,
        passed,
        detail,
    });
}

/// Balances (debit minus credit) by account code, August to November.
pub fn balances(d: &dyn Driver, company: u64) -> ApiResult<BTreeMap<String, i64>> {
    let codes: BTreeMap<u64, String> = accounts(d, company)
        .into_iter()
        .map(|(code, id)| (id, code))
        .collect();
    let rows: ApiResult<Vec<TrialBalanceRow>> = read(
        d,
        "morgan-ellis",
        "trial_balance",
        (company, None::<u64>, 202_608u32, 202_611u32),
    );
    rows.map(|rows| {
        rows.into_iter()
            .map(|r| {
                (
                    codes[&r.account_id].clone(),
                    r.debit_cents as i64 - r.credit_cents as i64,
                )
            })
            .collect()
    })
}

/// Runs every check. `own` is the owner's own company, which the scenario must
/// leave alone (`None` to skip that check); `people` is who opens Home.
pub fn check(d: &dyn Driver, o: &Outcome, own: Option<u64>, people: &[&Person]) -> Vec<Check> {
    let mut out = Vec::new();
    for c in data::COMPANIES {
        let company = o.companies[c.key];
        let got = match balances(d, company) {
            Ok(b) => b,
            Err(e) => {
                push(
                    &mut out,
                    format!("{}: trial balance", c.name),
                    false,
                    format!("{e:?}"),
                );
                continue;
            }
        };
        let total: i64 = got.values().sum();
        push(
            &mut out,
            format!("{}: debits equal credits", c.name),
            total == 0,
            format!("difference {total}"),
        );
        let want = o.expected.get(c.key).cloned().unwrap_or_default();
        let wrong: Vec<String> = want
            .by_code
            .iter()
            .filter(|(code, v)| got.get(**code).copied().unwrap_or(0) != **v)
            .map(|(code, v)| {
                format!(
                    "{code}: books {} expected {v}",
                    got.get(*code).copied().unwrap_or(0)
                )
            })
            .collect();
        push(
            &mut out,
            format!("{}: balances match the scenario", c.name),
            wrong.is_empty(),
            wrong.join("; "),
        );
        let want_revenue = -want.by_code.get("4000").copied().unwrap_or(0);
        let pl: ApiResult<StatementView> = read(
            d,
            "morgan-ellis",
            "statement",
            (StatementRequest {
                scope: ReportScopeKey::Company(company),
                kind: StatementKind::ProfitAndLoss,
                basis: ReportBasis::Accrual,
                from_period: 202_609,
                to_period: 202_611,
            },),
        );
        match pl {
            Ok(pl) => {
                let revenue: i64 = pl
                    .lines
                    .iter()
                    .filter(|l| l.section == StatementSection::Revenue)
                    .map(|l| l.amount_cents)
                    .sum();
                push(
                    &mut out,
                    format!("{}: revenue on the P&L", c.name),
                    revenue == want_revenue,
                    format!("P&L {revenue} expected {want_revenue}"),
                );
            }
            Err(e) => push(
                &mut out,
                format!("{}: P&L", c.name),
                false,
                format!("{e:?}"),
            ),
        }
    }

    if let Some(own) = own {
        let seen: ApiResult<Vec<TrialBalanceRow>> = read(
            d,
            "priya-nair",
            "trial_balance",
            (own, None::<u64>, 202_601u32, 202_612u32),
        );
        push(
            &mut out,
            "the scenario's accountant can't read the owner's own company".into(),
            matches!(seen, Err(ApiError::Denied(_))),
            format!("{:?}", seen.map(|r| r.len())),
        );
    }

    // Scope: a location manager sees only their place; staff can't read books.
    let pl_at = |who: &str, place: u64| -> ApiResult<StatementView> {
        read(
            d,
            who,
            "statement",
            (StatementRequest {
                scope: ReportScopeKey::Unit(place),
                kind: StatementKind::ProfitAndLoss,
                basis: ReportBasis::Accrual,
                from_period: 202_609,
                to_period: 202_611,
            },),
        )
    };
    let mine = pl_at("tina-vo", o.places["plano"]);
    push(
        &mut out,
        "a location manager reads their own place's P&L".into(),
        mine.is_ok(),
        format!("{:?}", mine.err()),
    );
    let other = pl_at("tina-vo", o.places["frisco"]);
    push(
        &mut out,
        "a location manager is denied another place's P&L".into(),
        matches!(other, Err(ApiError::Denied(_))),
        format!("{:?}", other.map(|_| "allowed")),
    );
    let staff: ApiResult<Vec<TrialBalanceRow>> = read(
        d,
        "mai-nguyen",
        "trial_balance",
        (o.companies["lotus"], None::<u64>, 202_609u32, 202_611u32),
    );
    push(
        &mut out,
        "staff are denied the trial balance".into(),
        staff.is_err(),
        format!("{:?}", staff.map(|r| r.len())),
    );

    // Home works for every role.
    let failed: Vec<String> = people
        .iter()
        .filter_map(|p| {
            let home: ApiResult<organization::home_api::HomeView> = call(d, p.slug, "home", ());
            home.err().map(|e| format!("{}: {e:?}", p.name))
        })
        .collect();
    push(
        &mut out,
        "Home opens for everyone".into(),
        failed.is_empty(),
        failed.join("; "),
    );
    out
}
