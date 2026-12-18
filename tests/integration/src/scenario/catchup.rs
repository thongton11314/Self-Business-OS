//! Staging catch-up (#571). Staging holds the version-2 quarter: the flows
//! versions 3 and 4 added run on the local replica only, because the network
//! can't move the clock. The quarter stage runs this after loading new
//! companies, so every company staging has gets what each screen needs, dated
//! from the run's own day:
//!
//! - the past week's shop shifts, planned and published, and the hours worked
//!   entered from the paper sign-in sheet as time fixes the managers approve
//!   (the app's way to add past time, up to 7 days back);
//! - wages for this month so far, a journal per place the finance controller
//!   approves;
//! - this month's point-of-sale files up to yesterday;
//! - Bluebonnet's invoices for last month's bookkeeping;
//! - customers, petty cash, time-off requests, HR's review cycle, next year's
//!   budgets (waiting for the owner) and last month's bank reconciliation.
//!
//! Each step looks first and skips what is there, so a second run adds
//! nothing. Steps only the owner may take (payroll registers, budget and
//! directive decisions, Home targets) are left for the owner.

use bos_core::localtime;
use organization::api::*;
use organization::invoices_api::*;
use organization::schedule_api::*;
use organization::time_api::*;

use super::data::*;
use super::driver::{call, read, Driver};
use super::extras::{CUSTOMERS, PETTY_CASH};
use super::shop::{job_at, open_on, plan_shift, REVIEW_CYCLE};
use super::upkeep::LEAVER;
use super::{
    accounts, add_days, all_went, at, day_of_week, keep_going, line, ok, Books, Outcome, Rng, SEED,
};

/// The reason on every time fix entered from the paper sheet; also how a
/// second run knows a person's week is in already.
pub const SHEET: &str = "Entered from the paper sign-in sheet";

/// Runs every catch-up step. `origin` is the app address invoice links use.
pub(super) fn catch_up(d: &dyn Driver, o: &mut Outcome, b: &mut Books, origin: &str) {
    let today = localtime::local_date(d.now_ns(), TZ);
    let saved = o.only.take();
    // Only companies whose quarter is in (they have a bank account).
    let not_yet = super::not_loaded_yet(d, o);
    o.only = Some(
        COMPANIES
            .iter()
            .map(|c| c.key)
            .filter(|k| !not_yet.contains(k))
            .collect(),
    );
    if o.only.as_ref().is_some_and(|k| k.is_empty()) {
        o.only = saved;
        return;
    }
    let mut rng = Rng::new(SEED ^ 0x0571);
    let mut s = Vec::new();
    let st = &mut s;
    keep_going(d, st, "drawers", || super::shop::add_drawers(d, o));
    keep_going(d, st, "items", || super::shop::hand_out_items(d, o));
    keep_going(d, st, "documents", || super::shop::sign_documents(d, o));
    keep_going(d, st, "shifts and hours", || {
        shifts_and_hours(d, o, b, &today)
    });
    keep_going(d, st, "sales", || {
        sales_this_month(d, o, &mut rng, b, &today)
    });
    keep_going(d, st, "wages", || wages_this_month(d, o, &today));
    keep_going(d, st, "invoices", || {
        bluebonnet_invoices(d, o, &today, origin)
    });
    keep_going(d, st, "customers", || customers(d, o));
    keep_going(d, st, "petty cash", || petty_cash(d, o));
    keep_going(d, st, "time off", || time_off(d, o, &today));
    keep_going(d, st, "reviews", || reviews(d, o, &today));
    keep_going(d, st, "budgets", || budgets(d, o));
    keep_going(d, st, "reconcile", || reconcile_last_month(d, o, &today));
    keep_going(d, st, "upkeep", || super::upkeep::fill(d, o));
    keep_going(d, st, "owner's screens", || super::extras::fill_live(d, o));
    o.only = saved;
    all_went(s);
}

/// Whether `place` belongs to a company this catch-up covers.
fn loaded(o: &Outcome, place: &str) -> bool {
    o.loading().any(|c| c.places.iter().any(|p| p.key == place))
}

/// Monday of the week `date` is in.
fn monday_of(date: &str) -> String {
    add_days(date, -day_of_week(date))
}

/// The past six days' shifts, planned and published, then the hours entered
/// as approved time fixes (on time to a few minutes late, from the seed).
fn shifts_and_hours(d: &dyn Driver, o: &mut Outcome, b: &mut Books, today: &str) {
    let first = add_days(today, -6);
    let yesterday = add_days(today, -1);
    let mut rng = Rng::new(SEED ^ 0x0572);
    for c in o
        .loading()
        .filter(|c| c.sells.is_shop())
        .collect::<Vec<_>>()
    {
        for p in c.places {
            let manager = manager_of(p.key);
            // The server who resigned (version 11) is off the schedule.
            let staff: Vec<_> = staff_at(p.key)
                .into_iter()
                .filter(|s| s.slug != LEAVER)
                .collect();
            // A person whose sheet is in already: the whole place is done.
            let done = staff.iter().any(|s| {
                let fixes: Vec<TimeFixView> =
                    ok("my_time_fixes", read(d, s.slug, "my_time_fixes", ()));
                fixes.iter().any(|f| f.reason == SHEET)
            });
            if done {
                continue;
            }
            let mut weeks: Vec<String> = Vec::new();
            let mut day = first.clone();
            while day <= yesterday {
                if open_on(c.sells, &day) {
                    let monday = monday_of(&day);
                    for s in &staff {
                        let Some((start, end)) = shift_for(s, c.sells, day_of_week(&day)) else {
                            continue;
                        };
                        plan_shift(
                            d,
                            manager,
                            ShiftInputView {
                                id: None,
                                place_id: o.places[p.key],
                                person_id: o.people[s.slug],
                                day: day.clone(),
                                start_min: start,
                                end_min: end,
                                confirm_license: None,
                            },
                        );
                        o.count("shifts published", 1);
                        if !weeks.contains(&monday) {
                            weeks.push(monday.clone());
                        }
                        // Mostly on time; now and then a few minutes late.
                        let late = if rng.chance(80) { 0 } else { rng.range(1, 12) };
                        let from = u64::from(start) + late;
                        let to = u64::from(end) + rng.range(0, 10);
                        let job = job_at(d, o, b, s.slug, p.key);
                        let fix: u64 = ok(
                            "staff enter a shift from the paper sheet",
                            call(
                                d,
                                s.slug,
                                "request_time_fix",
                                (TimeFixInput {
                                    entry_id: None,
                                    job_id: Some(job),
                                    start_ns: Some(at(&day, from / 60, from % 60)),
                                    end_ns: Some(at(&day, to / 60, to % 60)),
                                    reason: SHEET.into(),
                                },),
                            ),
                        );
                        ok::<()>(
                            "manager approves the shift from the sheet",
                            call(d, manager, "decide_time_fix", (fix, true, None::<String>)),
                        );
                        o.count("shifts from the sheet", 1);
                    }
                }
                day = add_days(&day, 1);
            }
            for monday in weeks {
                ok::<u32>(
                    "manager publishes the week",
                    call(d, manager, "publish_schedule", (o.places[p.key], monday)),
                );
            }
        }
    }
}

/// This month's point-of-sale files, the 1st to yesterday, for each shop
/// company that has none for the day yet.
fn sales_this_month(d: &dyn Driver, o: &mut Outcome, rng: &mut Rng, b: &mut Books, today: &str) {
    // December falls after the September to November balance checks.
    let checked = o.expected.clone();
    let mut day = format!("{}-01", &today[0..7]);
    while day.as_str() < today {
        let missing: Vec<&'static str> = o
            .loading()
            .filter(|c| c.sells.is_shop() && open_on(c.sells, &day))
            .filter(|c| {
                let v: Vec<organization::money_in::SalesDayView> = ok(
                    "sales days",
                    read(
                        d,
                        "morgan-ellis",
                        "list_sales_days",
                        (day.clone(), Some(o.places[c.places[0].key])),
                    ),
                );
                // A place with a point-of-sale connection lists every day,
                // with zeros until a file comes in.
                v.iter().all(|s| s.sales_cents == 0)
            })
            .map(|c| c.key)
            .collect();
        if !missing.is_empty() {
            o.count("sales days this month", missing.len() as u64);
            let all = o.only.replace(missing);
            super::sales_for_day(d, o, rng, b, &day, false);
            super::sales_for_day(d, o, rng, b, &day, true);
            o.only = all;
        }
        day = add_days(&day, 1);
    }
    o.expected = checked;
}

/// Wages for the month so far, one journal per company with a line per
/// place: each person's scheduled hours at their rate (managers 40 hours a
/// week), plus 7.65% employer payroll taxes, paid from the bank.
fn wages_this_month(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let first = format!("{}-01", &today[0..7]);
    if today == first {
        return;
    }
    let period: u32 =
        today[0..4].parse::<u32>().unwrap() * 100 + today[5..7].parse::<u32>().unwrap();
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let accounts = accounts(d, company);
        let rows: Vec<TrialBalanceRow> = ok(
            "trial balance",
            read(
                d,
                "morgan-ellis",
                "trial_balance",
                (company, None::<u64>, period, period),
            ),
        );
        if rows
            .iter()
            .any(|r| r.account_id == accounts["6000"] && r.debit_cents > 0)
        {
            continue;
        }
        let mut lines = Vec::new();
        let mut total = 0u64;
        for p in c.places {
            let mut wages = 0u64;
            let mut day = first.clone();
            while day.as_str() < today {
                let dow = day_of_week(&day);
                for s in staff_at(p.key).into_iter().filter(|s| s.slug != LEAVER) {
                    let minutes = if c.sells.is_shop() {
                        if !open_on(c.sells, &day) {
                            continue;
                        }
                        shift_for(s, c.sells, dow).map_or(0, |(a, b)| u64::from(b - a))
                    } else if dow < 5 {
                        465
                    } else {
                        0
                    };
                    wages += minutes * s.pay_cents / 60;
                }
                if dow < 5 {
                    wages += 8 * person(manager_of(p.key)).pay_cents;
                }
                day = add_days(&day, 1);
            }
            let taxes = wages * 765 / 10_000;
            lines.push(line(accounts["6000"], o.places[p.key], wages, 0));
            lines.push(line(accounts["6010"], o.places[p.key], taxes, 0));
            total += wages + taxes;
        }
        lines.push(line(accounts["1000"], o.places[c.places[0].key], 0, total));
        let jid: u64 = ok(
            "accountant enters wages from the payroll provider's report",
            call(
                d,
                "priya-nair",
                "create_journal",
                (NewJournal {
                    legal_entity_id: company,
                    entry_date: today.into(),
                    memo: format!(
                        "Wages and payroll taxes, {} to {}",
                        first,
                        add_days(today, -1)
                    ),
                    lines,
                    submit: true,
                },),
            ),
        );
        let approval: Approval = ok(
            "finance controller approves the wages",
            call(
                d,
                "morgan-ellis",
                "approve_journal",
                (
                    jid,
                    total,
                    "Matches the payroll provider's report".to_string(),
                ),
            ),
        );
        if approval == Approval::Posted {
            o.count("wage journals", 1);
        } else {
            eprintln!(
                "{}: wages wait for a second approval ({approval:?})",
                c.name
            );
        }
    }
}

/// Bluebonnet bills each hourly client for last month's bookkeeping.
fn bluebonnet_invoices(d: &dyn Driver, o: &mut Outcome, today: &str, origin: &str) {
    let acct = "priya-nair";
    if !o.loading().any(|c| c.key == "bluebonnet") {
        return;
    }
    let company = o.companies["bluebonnet"];
    let have: Vec<InvoiceView> = ok(
        "invoices",
        read(
            d,
            acct,
            "list_invoices",
            (InvoiceListRequest {
                status: None,
                legal_entity_id: company,
                before_id: None,
                limit: 5,
            },),
        ),
    );
    if !have.is_empty() {
        return;
    }
    let last_month = add_days(&format!("{}-01", &today[0..7]), -1);
    let clients: Vec<ClientView> = ok("clients", read(d, acct, "list_clients", (company,)));
    for (i, c) in CLIENTS
        .iter()
        .filter(|c| c.company == "bluebonnet" && c.hourly_cents > 0)
        .enumerate()
    {
        let client = clients
            .iter()
            .find(|x| x.name == c.name)
            .expect("client")
            .id;
        let hours = 34 + 9 * i as u64;
        let draft: u64 = ok(
            "accountant drafts last month's invoice",
            call(
                d,
                acct,
                "create_invoice",
                (InvoiceDraft {
                    client_id: client,
                    memo: format!("Bookkeeping, {}", &last_month[0..7]),
                    lines: vec![InvoiceLineInput {
                        description: "Monthly books and reconciliations".into(),
                        quantity_milli: hours * 1_000,
                        unit_price_cents: c.hourly_cents,
                        account_id: None,
                    }],
                },),
            ),
        );
        ok::<SentInvoice>(
            "accountant sends the invoice",
            call(
                d,
                acct,
                "send_invoice",
                (SendInvoiceRequest {
                    invoice_id: draft,
                    issue_date: today.into(),
                    app_origin: origin.into(),
                },),
            ),
        );
        o.count("invoices", 1);
    }
}

fn customers(d: &dyn Driver, o: &mut Outcome) {
    for &(place, first, last, email, phone, marketing) in CUSTOMERS {
        if !loaded(o, place) {
            continue;
        }
        let contact = email.or(phone).expect("contact");
        // Before the first customer is saved there's no matching key yet:
        // nobody to find.
        let found: ApiResult<Vec<CustomerSummaryView>> = call(
            d,
            manager_of(place),
            "find_customers_by_contact",
            (contact.to_string(),),
        );
        if found.is_ok_and(|f| !f.is_empty()) {
            continue;
        }
        ok::<u64>(
            "the manager adds a regular customer",
            call(
                d,
                manager_of(place),
                "save_customer",
                (SaveCustomer {
                    id: None,
                    consent_marketing: marketing,
                    email: email.map(Into::into),
                    first_name: first.into(),
                    home_unit_id: o.places[place],
                    last_name: last.into(),
                    phone: phone.map(Into::into),
                    consent_reminders: true,
                },),
            ),
        );
        o.count("customers", 1);
    }
}

fn petty_cash(d: &dyn Driver, o: &mut Outcome) {
    for &(place, top_up, counted) in PETTY_CASH {
        if !loaded(o, place) {
            continue;
        }
        let have: Vec<PettyCashFundView> = ok(
            "petty cash funds",
            read(d, "priya-nair", "list_petty_cash", (Some(o.places[place]),)),
        );
        if !have.is_empty() {
            continue;
        }
        let company = COMPANIES
            .iter()
            .find(|c| c.places.iter().any(|p| p.key == place))
            .expect("company");
        let fund: u64 = ok(
            "the accountant opens a petty cash fund",
            call(
                d,
                "priya-nair",
                "open_petty_cash",
                (o.places[place], "Front desk tin".to_string()),
            ),
        );
        let banks: Vec<BankAccountView> = ok(
            "bank accounts",
            read(
                d,
                "priya-nair",
                "list_bank_accounts",
                (o.companies[company.key],),
            ),
        );
        ok::<u64>(
            "the accountant tops the fund up from the bank",
            call(
                d,
                "priya-nair",
                "top_up_petty_cash",
                (PettyCashTopUpInput {
                    fund_id: fund,
                    amount_cents: top_up,
                    bank_account_id: banks[0].id,
                },),
            ),
        );
        ok::<u64>(
            "the accountant counts the fund",
            call(d, "priya-nair", "count_petty_cash", (fund, counted)),
        );
        o.count("petty cash funds", 1);
    }
}

/// Requests ahead of the holidays, waiting for the managers (approving paid
/// time off needs the pay schedule, which only the owner sets).
fn time_off(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let asks: [(&str, TimeOffRequestKind, i64, i64, &str); 3] = [
        (
            "anh-le",
            TimeOffRequestKind::Vacation,
            10,
            13,
            "Family trip for the holidays",
        ),
        (
            "emily-chen",
            TimeOffRequestKind::Vacation,
            20,
            24,
            "Visiting my parents",
        ),
        (
            "noah-patel",
            TimeOffRequestKind::Unpaid,
            6,
            6,
            "Moving apartments",
        ),
    ];
    for (slug, kind, from, to, note) in asks {
        if !loaded(o, person(slug).place.expect("place")) {
            continue;
        }
        let mine: Vec<TimeOffRequestView> =
            ok("my time off", read(d, slug, "my_time_off_requests", ()));
        if !mine.is_empty() {
            continue;
        }
        ok::<u64>(
            "staff ask for time off",
            call(
                d,
                slug,
                "request_time_off",
                (TimeOffRequestInput {
                    minutes_per_day: 8 * 60,
                    first_day: add_days(today, from),
                    last_day: add_days(today, to),
                    kind,
                    note: note.into(),
                },),
            ),
        );
        o.count("time off asked", 1);
    }
}

/// HR's fall review cycle, due over the next two weeks.
fn reviews(d: &dyn Driver, o: &mut Outcome, today: &str) {
    use organization::perf_reviews_api::{PerfCycleInput, PerfCycleStarted, PerfCycleView};
    let cycles: Vec<PerfCycleView> = ok("cycles", read(d, "linh-tran", "perf_review_cycles", ()));
    if cycles.iter().any(|c| c.name == REVIEW_CYCLE) {
        return;
    }
    let started: PerfCycleStarted = ok(
        "HR starts the fall review cycle",
        call(
            d,
            "linh-tran",
            "start_perf_review_cycle",
            (PerfCycleInput {
                name: REVIEW_CYCLE.into(),
                first_day: "2026-09-01".into(),
                last_day: "2026-11-30".into(),
                self_due: add_days(today, 7),
                manager_due: add_days(today, 14),
                company_id: None,
            },),
        ),
    );
    o.count("reviews opened", u64::from(started.reviews));
}

/// Each shop manager starts 2027 from this year plus 5% and submits it; the
/// owner decides.
fn budgets(d: &dyn Driver, o: &mut Outcome) {
    use organization::budgets_api::BudgetVersionsView;
    for c in o
        .loading()
        .filter(|c| c.sells.is_shop())
        .collect::<Vec<_>>()
    {
        for p in c.places {
            let manager = manager_of(p.key);
            let v: BudgetVersionsView = ok(
                "budget versions",
                read(d, manager, "budget_versions", (o.places[p.key], 2027u32)),
            );
            if !v.versions.is_empty() {
                continue;
            }
            let id: u64 = ok(
                "manager starts next year's budget",
                call(d, manager, "start_budget", (o.places[p.key], 2027u32)),
            );
            ok::<()>(
                "manager fills it from this year plus 5%",
                call(d, manager, "fill_budget_from_last_year", (id, 5i32)),
            );
            ok::<()>(
                "manager submits the budget",
                call(d, manager, "submit_budget", (id,)),
            );
            o.count("budgets submitted", 1);
        }
    }
    decide_budgets(d, o);
    what_if(d, o);
}

/// The owner's part, by the runner (a Global Admin has every owner power,
/// decision 0086): every submitted 2027 budget approved, Richardson's sent
/// back, as in the local run (#676).
fn decide_budgets(d: &dyn Driver, o: &mut Outcome) {
    use organization::budgets_api::{BudgetStatus, BudgetVersionsView};
    let back = super::shop::BUDGET_SENT_BACK;
    for c in o
        .loading()
        .filter(|c| c.sells.is_shop())
        .collect::<Vec<_>>()
    {
        for p in c.places {
            let v: BudgetVersionsView = ok(
                "budget versions",
                read(d, RUNNER, "budget_versions", (o.places[p.key], 2027u32)),
            );
            for b in v
                .versions
                .iter()
                .filter(|b| b.status == BudgetStatus::Submitted)
            {
                let approve = p.key != back.0;
                ok::<()>(
                    "the owner decides a budget",
                    call(
                        d,
                        RUNNER,
                        "decide_budget",
                        (b.id, approve, if approve { "" } else { back.1 }.to_string()),
                    ),
                );
                o.count("budgets decided", 1);
            }
        }
    }
}

/// The finance controller's what-if, once.
fn what_if(d: &dyn Driver, o: &mut Outcome) {
    use organization::scenarios_api::SavedScenarioView;
    if !o.loading().any(|c| c.key == "crumb") {
        return;
    }
    let saved: Vec<SavedScenarioView> = ok(
        "what-ifs",
        read(d, "morgan-ellis", "scenarios", (o.companies["crumb"],)),
    );
    if saved.is_empty() {
        super::shop::save_what_if(d, o);
    }
}

/// Last month's statement agreed and signed off, where nothing is left to
/// review: the accountant prepares, the finance controller signs.
fn reconcile_last_month(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let month = add_days(&format!("{}-01", &today[0..7]), -1)[0..7].to_string();
    for c in o.loading().collect::<Vec<_>>() {
        let banks: Vec<BankAccountView> = ok(
            "bank accounts",
            read(d, "priya-nair", "list_bank_accounts", (o.companies[c.key],)),
        );
        let Some(bank) = banks.first().map(|b| b.id) else {
            continue;
        };
        let now: BankReconciliationView = ok(
            "bank reconciliation",
            read(
                d,
                "priya-nair",
                "bank_reconciliation",
                (bank, month.clone()),
            ),
        );
        if now.signed_off_by.is_some() || now.lines_to_review > 0 {
            continue;
        }
        super::tick_what_the_statement_shows(d, bank, &month);
        ok::<BankReconciliationView>(
            "the accountant agrees the month to the statement",
            call(
                d,
                "priya-nair",
                "prepare_bank_reconciliation",
                (bank, month.clone(), now.book_end_cents, None::<u64>),
            ),
        );
        ok::<BankReconciliationView>(
            "the finance controller signs the month off",
            call(
                d,
                "morgan-ellis",
                "sign_off_bank_reconciliation",
                (bank, month.clone()),
            ),
        );
        o.count("bank months signed off", 1);
    }
}
