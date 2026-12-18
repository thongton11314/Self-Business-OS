//! The checks after a run: the books match what the scenario did, and each
//! person sees what their role allows. The local test asserts every check; the
//! staging run (#431) prints them as its report.

use std::collections::BTreeMap;

use organization::api::*;
use organization::books_api::*;

use super::data::{self, Person};
use super::driver::{read, Driver};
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
    // Only the companies this run loaded: on staging, the ones an earlier
    // version loaded already were checked then.
    for c in o.loading() {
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
        // The server who resigned has no access once her last day passes.
        .filter(|p| p.slug != super::upkeep::LEAVER)
        .filter_map(|p| {
            let home: ApiResult<organization::home_api::HomeView> =
                read(d, p.slug, "home_view", ());
            home.err().map(|e| format!("{}: {e:?}", p.name))
        })
        .collect();
    push(
        &mut out,
        "Home opens for everyone".into(),
        failed.is_empty(),
        failed.join("; "),
    );
    version_3(d, o, &mut out);
    version_4(d, o, &mut out);
    version_10(d, o, &mut out);
    version_11(d, o, &mut out);
    out
}

/// Version 10 (#676): the regulars on the sales files fill each salon's and
/// bakery's loyalty screen: customers, visits, and someone at risk.
fn version_10(d: &dyn Driver, o: &Outcome, out: &mut Vec<Check>) {
    use super::data::Sells;
    use organization::customers_api::{CustomerFilter, CustomerSummaryView};
    use organization::loyalty_api::LoyaltyView;
    if !o.counts.contains_key("customer visits") {
        return;
    }
    for c in o
        .loading()
        .filter(|c| matches!(c.sells, Sells::Salon | Sells::Bakery))
    {
        for p in c.places {
            let Some(unit) = o.places.get(p.key) else {
                continue;
            };
            // On the network the loyalty figures refresh once a day (the timer),
            // so there the check reads the customer list instead.
            if !d.moves_clock() {
                let list: ApiResult<Vec<CustomerSummaryView>> = read(
                    d,
                    data::manager_of(p.key),
                    "list_customers",
                    (CustomerFilter {
                        name: None,
                        offset: 0,
                        limit: 500,
                        home_unit_id: Some(*unit),
                    },),
                );
                push(
                    out,
                    format!("{} has regulars with visits", p.name),
                    list.as_ref()
                        .is_ok_and(|v| v.len() >= 100 && v.iter().any(|c| c.visits > 1)),
                    format!("{:?}", list.map(|v| v.len())),
                );
                continue;
            }
            let l: ApiResult<LoyaltyView> = read(
                d,
                super::OWNER,
                "customer_loyalty",
                (ReportScopeKey::Unit(*unit),),
            );
            push(
                out,
                format!("{} has regulars, visits and someone at risk", p.name),
                l.as_ref().is_ok_and(|v| {
                    v.customers_all >= 100 && v.visits_12m > v.customers_12m && v.at_risk_total >= 1
                }),
                format!(
                    "{:?}",
                    l.map(|v| (
                        v.customers_all,
                        v.customers_12m,
                        v.visits_12m,
                        v.at_risk_total
                    ))
                ),
            );
        }
    }
}

/// Version 11 (#676): every place hands out keys, uniforms or equipment; every
/// company keeps license types, licenses and repeating bills; the new hires
/// and the server who resigned show on Joining and leaving.
fn version_11(d: &dyn Driver, o: &Outcome, out: &mut Vec<Check>) {
    use super::upkeep::{HIRES, LEAVER, LICENSE_MISSING};
    use organization::bills_api::BillRepeatView;
    use organization::hiring_api::JoinLeaveView;
    use organization::holdings_api::HeldItemView;
    use organization::licenses_api::{LicenseTypeView, LicensesView};
    for c in o.loading() {
        let Some(&company) = o.companies.get(c.key) else {
            continue;
        };
        let types: ApiResult<Vec<LicenseTypeView>> =
            read(d, "linh-tran", "license_types", (company,));
        let repeats: ApiResult<Vec<BillRepeatView>> =
            read(d, "priya-nair", "list_bill_repeats", (company,));
        let empty: Vec<&str> = c
            .places
            .iter()
            .filter(|p| {
                let items: ApiResult<Vec<HeldItemView>> = read(
                    d,
                    data::manager_of(p.key),
                    "held_items",
                    (o.places[p.key], false),
                );
                !items.is_ok_and(|v| v.iter().any(|i| i.holding.is_some()))
            })
            .map(|p| p.name)
            .collect();
        push(
            out,
            format!(
                "{} keeps licenses, repeating bills and handed-out items",
                c.name
            ),
            types.as_ref().is_ok_and(|t| !t.is_empty())
                && repeats.as_ref().is_ok_and(|r| r.len() >= c.places.len())
                && empty.is_empty(),
            format!(
                "types {:?}, repeats {:?}, places with nothing handed out {:?}",
                types.map(|t| t.len()),
                repeats.map(|r| r.len()),
                empty
            ),
        );
    }
    let licenses: ApiResult<LicensesView> = read(d, "linh-tran", "licenses", (None::<u64>,));
    if o.counts.contains_key("licenses") {
        let missing_one = o.loading().any(|c| c.key == "taproom");
        push(
            out,
            "licenses are on file, with one missing where expected".into(),
            licenses.as_ref().is_ok_and(|l| {
                l.licenses.len() >= 10
                    && (!missing_one
                        || l.missing
                            .iter()
                            .any(|m| m.holder == data::person(LICENSE_MISSING).name))
            }),
            format!(
                "{:?}",
                licenses.map(|l| (l.licenses.len(), l.missing.len()))
            ),
        );
    }
    let people: ApiResult<Vec<JoinLeaveView>> =
        read(d, "linh-tran", "joining_leaving", (None::<u64>,));
    if o.counts.contains_key("hires asked") {
        let names: Vec<&str> = HIRES
            .iter()
            .filter(|h| {
                o.loading()
                    .any(|c| c.key == data::company_of_place(h.0).key)
            })
            .map(|h| h.1)
            .collect();
        let leaving = o.counts.contains_key("last days recorded");
        push(
            out,
            "Joining and leaving shows the new hires and the server who resigned".into(),
            people.as_ref().is_ok_and(|v| {
                names
                    .iter()
                    .filter(|n| HIRES.iter().any(|h| h.1 == **n && h.4))
                    .all(|n| v.iter().any(|p| !p.leaving && p.name == *n))
                    && (!leaving
                        || v.iter()
                            .any(|p| p.leaving && p.name == data::person(LEAVER).name))
            }),
            format!(
                "{:?}",
                people.map(|v| v
                    .iter()
                    .map(|p| (p.name.clone(), p.leaving))
                    .collect::<Vec<_>>())
            ),
        );
    }
}

/// Version 3 (#555): pins, Team hours, the move, drawers and budgets.
fn version_3(d: &dyn Driver, o: &Outcome, out: &mut Vec<Check>) {
    use organization::map_api::MapView;

    // Every place has its pin on the map (the map shows the places on the
    // viewer's Home, so the finance controller, who oversees them all).
    let map: ApiResult<MapView> = read(d, "morgan-ellis", "locations_map", ());
    let missing: Vec<String> = match &map {
        Ok(m) => data::COMPANIES
            .iter()
            .flat_map(|c| c.places)
            .filter(|p| {
                !m.pins.iter().any(|pin| {
                    pin.node_id == o.places[p.key]
                        && pin.lat_e6 == Some(p.pin.0)
                        && pin.lng_e6 == Some(p.pin.1)
                })
            })
            .map(|p| p.name.to_string())
            .collect(),
        Err(e) => vec![format!("{e:?}")],
    };
    push(
        out,
        "every place has its pin on the locations map".into(),
        missing.is_empty(),
        missing.join("; "),
    );

    // Local runs only from here: shifts, clock-ins, drawers, the move and
    // budgets need the clock to move (see `Driver::moves_clock`).
    if o.team.is_empty() {
        return;
    }
    // Team hours for November match each shop person's shifts and punches.
    let from = super::at("2026-11-01", 0, 0);
    let to = super::at("2026-12-01", 0, 0);
    let hours: ApiResult<organization::time_api::TeamHoursView> =
        read(d, "linh-tran", "time_team_hours", (None::<u64>, from, to));
    let mut wrong = Vec::new();
    match &hours {
        Ok(h) => {
            for (slug, want) in &o.team {
                let id = o.people[slug];
                let Some(row) = h.rows.iter().find(|r| r.person_id == id) else {
                    wrong.push(format!("{slug}: no row"));
                    continue;
                };
                let got = (row.on_time, row.late, row.no_shows);
                if got != (want.on_time, want.late, want.no_shows) {
                    wrong.push(format!(
                        "{slug}: on time, late, no-shows {got:?}, expected {:?}",
                        (want.on_time, want.late, want.no_shows)
                    ));
                }
                // Each call moves the replica's clock a hair, so a shift can
                // count a minute short.
                let ot = want.overtime_minutes();
                if row.overtime_minutes.abs_diff(ot) > 7 {
                    wrong.push(format!(
                        "{slug}: overtime {} minutes, expected {ot}",
                        row.overtime_minutes
                    ));
                }
            }
        }
        Err(e) => wrong.push(format!("{e:?}")),
    }
    push(
        out,
        "Team hours for November match the shifts and clock-ins".into(),
        wrong.is_empty(),
        wrong.join("; "),
    );
    let ot = o
        .team
        .get(data::OVERTIME)
        .map_or(0, |t| t.overtime_minutes());
    push(
        out,
        "the six-morning baker shows overtime".into(),
        ot >= 4 * 5 * 60,
        format!("{ot} minutes"),
    );
    let edge = &o.team[super::shop::GRACE_EDGE];
    push(
        out,
        "a second inside the 5-minute grace is on time, a second past it is late".into(),
        edge.on_time >= 1 && edge.late >= 1,
        format!("{edge:?}"),
    );

    // The move: on the person's record, and their clock is at the new salon only.
    let mv = &data::MOVE;
    let moves: ApiResult<Vec<organization::moves_api::MoveView>> =
        read(d, "linh-tran", "person_moves", (o.people[mv.slug],));
    let moved = moves.as_ref().is_ok_and(|m| {
        m.iter()
            .any(|m| m.to_place == o.places[mv.to] && m.first_day == mv.first_day && !m.cancelled)
    });
    push(
        out,
        "the technician's move shows on their record".into(),
        moved,
        format!("{moves:?}"),
    );
    let now = d.now_ns();
    let mine: ApiResult<organization::time_api::MyTimeView> =
        read(d, mv.slug, "my_time", (now - 86_400_000_000_000, now));
    let places: Vec<u64> = mine
        .as_ref()
        .map(|m| m.places.iter().map(|p| p.place_id).collect())
        .unwrap_or_default();
    push(
        out,
        "after the move they clock in at the new salon only".into(),
        places == vec![o.places[mv.to]],
        format!("{places:?}"),
    );

    // Drawers: nothing waits for review, and the cash drawers account is
    // emptied into bags every night (checked by balance above).
    let waiting: ApiResult<Vec<organization::cash_api::CashCloseView>> =
        read(d, super::OWNER, "cash_closes_to_review", ());
    push(
        out,
        "no drawer close waits for the owner".into(),
        waiting.as_ref().is_ok_and(|w| w.is_empty()),
        format!("{:?}", waiting.map(|w| w.len())),
    );

    // Budgets for 2027: approved, except the one the owner sent back.
    use organization::budgets_api::{BudgetStatus, BudgetVersionsView};
    let mut wrong = Vec::new();
    for c in data::COMPANIES.iter().filter(|c| c.sells.is_shop()) {
        for p in c.places {
            // The place's manager reads it: staging has no owner sign-in (#676).
            let v: ApiResult<BudgetVersionsView> = read(
                d,
                data::manager_of(p.key),
                "budget_versions",
                (o.places[p.key], 2027u32),
            );
            let want = if p.key == super::shop::BUDGET_SENT_BACK.0 {
                BudgetStatus::Returned
            } else {
                BudgetStatus::Approved
            };
            match v {
                Ok(v) if v.versions.iter().any(|x| x.status == want) => {}
                other => wrong.push(format!("{}: {other:?}", p.name)),
            }
        }
    }
    push(
        out,
        "2027 budgets are approved, one sent back".into(),
        wrong.is_empty(),
        wrong.join("; "),
    );

    // The fall review cycle is open with a review per person.
    let cycles: ApiResult<Vec<organization::perf_reviews_api::PerfCycleView>> =
        read(d, "linh-tran", "perf_review_cycles", ());
    push(
        out,
        "HR's fall review cycle is open".into(),
        cycles
            .as_ref()
            .is_ok_and(|c| c.iter().any(|c| c.name == super::shop::REVIEW_CYCLE)),
        format!("{cycles:?}"),
    );
}

/// Version 4 (#564): the screens version 3 left empty have something to show,
/// and some of it waits for a decision. Only where the run did them (not on
/// the network).
fn version_4(d: &dyn Driver, o: &Outcome, out: &mut Vec<Check>) {
    use super::extras;
    use organization::directives_api::{DirectiveStatus, DirectiveView};
    use organization::payroll_api::PayStubView;
    use organization::time_api::{TimeFixView, TimeOffRequestView};
    // The local run's last day only: staging loads these screens without the
    // time fixes, the move or linked pay stubs these checks read (#676).
    if !o.counts.contains_key("directives sent") || !d.moves_clock() {
        return;
    }
    let off: ApiResult<Vec<TimeOffRequestView>> =
        read(d, "marcus-reed", "time_off_requests_to_decide", ());
    push(
        out,
        "a time-off request waits for the bakery manager".into(),
        off.as_ref().is_ok_and(|v| v.len() == 1),
        format!("{:?}", off.map(|v| v.len())),
    );
    let fixes: ApiResult<Vec<TimeFixView>> = read(d, "rosa-delgado", "time_fixes_to_approve", ());
    push(
        out,
        "a time fix waits for the salon manager".into(),
        fixes.as_ref().is_ok_and(|v| v.len() == 1),
        format!("{:?}", fixes.map(|v| v.len())),
    );
    let open: ApiResult<Vec<DirectiveView>> = read(d, "jake-whitfield", "directives", ());
    push(
        out,
        "the owner's directive is open for the bar manager".into(),
        open.as_ref()
            .is_ok_and(|v| v.iter().any(|x| x.status == DirectiveStatus::Open)),
        format!("{:?}", open.map(|v| v.len())),
    );
    if o.counts.contains_key("announcements sent") {
        use organization::announcements_api::{AnnouncementView, MyAnnouncementView};
        let mine: ApiResult<Vec<MyAnnouncementView>> =
            read(d, "jessica-lam", "my_announcements", ());
        push(
            out,
            "after her move to Frisco, Jessica sees the holiday hours but not Plano's glove rule"
                .into(),
            mine.as_ref()
                .is_ok_and(|v| v.len() == 1 && v[0].title == "Holiday hours" && !v[0].read),
            format!(
                "{:?}",
                mine.map(|v| v.into_iter().map(|a| a.title).collect::<Vec<_>>())
            ),
        );
        let sent: ApiResult<Vec<AnnouncementView>> = read(d, "tina-vo", "announcements", ());
        push(
            out,
            "the Plano manager sees who has read the glove rule".into(),
            sent.as_ref().is_ok_and(|v| {
                v.iter()
                    .any(|a| a.title == "New glove rule" && a.read_count == 1 && a.can_remind)
            }),
            format!(
                "{:?}",
                sent.map(|v| v
                    .iter()
                    .map(|a| (a.title.clone(), a.read_count, a.audience_count))
                    .collect::<Vec<_>>())
            ),
        );
    }
    if o.counts.contains_key("training programs published") {
        use organization::training_api::TrainingSummaryView;
        let mine: ApiResult<Vec<TrainingSummaryView>> = read(d, "tina-vo", "training_programs", ());
        push(
            out,
            "the Plano manager sees the three programs and edits only her own".into(),
            mine.as_ref().is_ok_and(|v| {
                v.len() == 3
                    && v.iter().any(|s| {
                        s.title.starts_with("Front desk")
                            && s.can_edit
                            && s.made_by_manager.is_some()
                    })
                    && v.iter()
                        .any(|s| s.title.starts_with("Tool cleaning") && !s.can_edit)
            }),
            format!(
                "{:?}",
                mine.map(|v| v
                    .into_iter()
                    .map(|s| (s.title, s.can_edit, s.assigned))
                    .collect::<Vec<_>>())
            ),
        );
        use organization::training_api::{MyTrainingView, TrainingCopyView, TrainingStepState};
        let jessica: ApiResult<Vec<MyTrainingView>> = read(d, "jessica-lam", "my_training", ());
        let tool = jessica.as_ref().ok().and_then(|v| {
            v.iter()
                .find(|c| c.title.starts_with("Tool cleaning"))
                .map(|c| c.id)
        });
        let rules = jessica.as_ref().ok().and_then(|v| {
            v.iter()
                .find(|c| c.title.starts_with("Company rules"))
                .map(|c| c.id)
        });
        push(
            out,
            "Jessica has tool cleaning to do on her phone".into(),
            jessica.as_ref().is_ok_and(|v| {
                tool.is_some()
                    && v.iter()
                        .filter(|c| !c.title.starts_with("Company rules"))
                        .all(|c| c.completed_at_ns.is_none() && c.steps_done == 0)
            }),
            format!(
                "{:?}",
                jessica.map(|v| v.into_iter().map(|c| c.title).collect::<Vec<_>>())
            ),
        );
        let signed: Option<ApiResult<TrainingCopyView>> =
            rules.map(|id| read(d, "jessica-lam", "training_copy", (id,)));
        push(
            out,
            "Jessica finished the company rules by signing the tips policy (#645)".into(),
            signed.as_ref().is_some_and(|r| {
                r.as_ref().is_ok_and(|c| {
                    c.completed_at_ns.is_some()
                        && c.steps[1].state == TrainingStepState::Done
                        && c.steps[1]
                            .doc
                            .as_ref()
                            .is_some_and(|x| x.signed_latest && x.signature_id.is_some())
                })
            }),
            format!("{:?}", signed.map(|r| r.map(|c| c.completed_at_ns))),
        );
        let first: Option<ApiResult<TrainingCopyView>> =
            tool.map(|id| read(d, "jessica-lam", "training_copy", (id,)));
        let theirs: Option<ApiResult<TrainingCopyView>> =
            tool.map(|id| read(d, "tina-vo", "training_copy", (id,)));
        push(
            out,
            "only Jessica opens her copy, at its first step".into(),
            first.as_ref().is_some_and(|r| {
                r.as_ref()
                    .is_ok_and(|c| c.steps[0].state == TrainingStepState::Now)
            }) && theirs.as_ref().is_some_and(|r| r.is_err()),
            format!(
                "{:?} / {:?}",
                first.map(|r| r.is_ok()),
                theirs.map(|r| r.is_ok())
            ),
        );
    }
    let mut wrong = Vec::new();
    for c in o.loading() {
        let banks: ApiResult<Vec<BankAccountView>> = read(
            d,
            "morgan-ellis",
            "list_bank_accounts",
            (o.companies[c.key],),
        );
        let Some(bank) = banks.ok().and_then(|b| b.first().map(|b| b.id)) else {
            wrong.push(format!("{}: no bank account", c.name));
            continue;
        };
        let rec: ApiResult<BankReconciliationView> = read(
            d,
            "morgan-ellis",
            "bank_reconciliation",
            (bank, "2026-11".to_string()),
        );
        match rec {
            Ok(r)
                if r.signed_off_by.is_some() && r.statement_end_cents == Some(r.book_end_cents) => {
            }
            other => wrong.push(format!("{}: {other:?}", c.name)),
        }
    }
    push(
        out,
        "November's bank statement is signed off for every company".into(),
        wrong.is_empty(),
        wrong.join("; "),
    );
    let stubs: ApiResult<Vec<PayStubView>> = read(d, "ethan-brooks", "my_pay_stubs", ());
    push(
        out,
        "a bookkeeper sees their pay stub".into(),
        stubs
            .as_ref()
            .is_ok_and(|v| v.iter().any(|s| s.period_start == extras::PAY_START)),
        format!("{:?}", stubs.map(|v| v.len())),
    );
}
