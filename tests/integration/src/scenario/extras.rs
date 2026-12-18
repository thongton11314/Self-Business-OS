//! Version 4 of the scenario (#564): the screens version 3 left empty. On the
//! run's last day the people who would do it in real life ask for time off,
//! ask to fix a missed clock-in, send and answer directives, reconcile
//! November's bank statement, run petty cash, add customers, set Home targets
//! and run a payroll period for the bookkeeping office. Some of it is left
//! waiting on purpose, so Tasks has something to act on.
//!
//! Everything is dated in December, after the August-November window the
//! balance checks read, and none of it draws from the random streams, so the
//! earlier versions' figures don't move.

use organization::announcements_api::*;
use organization::api::*;
use organization::directives_api::*;
use organization::home_api::HomeTargetView;
use organization::payroll_api::*;
use organization::time_api::*;
use organization::training_api::*;

use super::data::*;
use super::driver::{call, read, Driver};
use super::shop::job_at;
use super::{
    all_went, at, keep_going, ok, Books, Outcome, BANK_FEE_CENTS, OPENING_CAPITAL_CENTS, OWNER,
};

/// Time off: (person, kind, first day, last day, hours a day, note, approved).
pub const TIME_OFF: &[(&str, TimeOffRequestKind, &str, &str, u32, &str, bool)] = &[
    (
        "anh-le",
        TimeOffRequestKind::Vacation,
        "2026-12-21",
        "2026-12-24",
        8,
        "Family trip for the holidays",
        true,
    ),
    (
        "thu-ha",
        TimeOffRequestKind::Sick,
        "2026-12-03",
        "2026-12-03",
        8,
        "Flu",
        true,
    ),
    (
        "emily-chen",
        TimeOffRequestKind::Vacation,
        "2027-01-04",
        "2027-01-08",
        8,
        "Visiting my parents",
        false,
    ),
];

/// Missed clock-ins: (person, place, day, from, to, reason, sent back with).
/// (person, place, day, from (hour, minute), to, reason, sent back with).
type Fix = (
    &'static str,
    &'static str,
    &'static str,
    (u64, u64),
    (u64, u64),
    &'static str,
    Option<&'static str>,
);

pub const TIME_FIXES: &[Fix] = &[
    (
        "brianna-cole",
        "frisco",
        "2026-12-05",
        (9, 0),
        (10, 30),
        "Came in early for a bridal party and forgot to clock in",
        Some("We open at noon on Saturdays; ask me before coming in early"),
    ),
    (
        "olivia-grant",
        "richardson",
        "2026-12-06",
        (8, 0),
        (9, 30),
        "Took the supply delivery before opening; forgot to clock in",
        None,
    ),
];

/// (sender, places, title, message, show until, readers).
pub type Announcement = (
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

/// Announcements on board 114 (#628): (sender, places, title, message, show
/// until, readers). An empty place list is everyone.
pub const ANNOUNCEMENTS: &[Announcement] = &[
    (
        OWNER,
        &[],
        "Holiday hours",
        "Every shop closes Dec 25 and opens at noon Jan 1.",
        "2027-01-02",
        &["tina-vo", "jake-whitfield"],
    ),
    (
        "tina-vo",
        &["plano"],
        "New glove rule",
        "Fresh gloves for every pedicure, starting Monday.",
        "2027-01-15",
        &["mai-nguyen"],
    ),
];

/// Directives from the owner: (place, recipient, text, due, answer).
pub const DIRECTIVES: &[(&str, &str, &str, &str, Option<&str>)] = &[
    (
        "plano",
        "tina-vo",
        "Send me the holiday hours for the salon",
        "2026-12-11",
        Some("Open 10 to 4 on Dec 24, closed Dec 25, normal hours after"),
    ),
    (
        "greenville",
        "jake-whitfield",
        "Price out a second ice machine before New Year's Eve",
        "2026-12-18",
        None,
    ),
];

/// Petty cash: (place, opening top-up, counted at the end). The second count
/// is more than $10 short, so it waits for review.
pub const PETTY_CASH: &[(&str, i64, i64)] = &[
    ("plano", 30_000, 30_000),
    ("frisco", 30_000, 28_650),
    ("richardson", 30_000, 29_800),
];

/// Customers: (place, first, last, email, phone, marketing consent).
/// (place, first name, last name, email, phone, marketing consent).
type Customer = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    bool,
);

pub const CUSTOMERS: &[Customer] = &[
    (
        "plano",
        "Ashley",
        "Turner",
        Some("ashley.turner@example.com"),
        Some("+14695550141"),
        true,
    ),
    ("plano", "Monica", "Lee", None, Some("+14695550142"), false),
    (
        "frisco",
        "Kimberly",
        "Wright",
        Some("kim.wright@example.com"),
        None,
        true,
    ),
    (
        "frisco",
        "Danielle",
        "Brooks",
        Some("danielle.b@example.com"),
        Some("+14695550144"),
        false,
    ),
    (
        "richardson",
        "Lauren",
        "Hughes",
        Some("lauren.hughes@example.com"),
        Some("+19725550145"),
        true,
    ),
    (
        "deep-ellum",
        "Chris",
        "Morales",
        Some("chris.morales@example.com"),
        None,
        true,
    ),
    (
        "deep-ellum",
        "Taylor",
        "Nguyen",
        None,
        Some("+12145550147"),
        false,
    ),
    (
        "south-congress",
        "Jordan",
        "Bell",
        Some("jordan.bell@example.com"),
        Some("+15125550148"),
        true,
    ),
    (
        "south-congress",
        "Riley",
        "Foster",
        Some("riley.foster@example.com"),
        None,
        false,
    ),
];

/// Home targets per company: (margin in basis points, cash floor).
pub const TARGETS: &[(&str, i64, i64)] = &[
    ("lotus", 1_800, 2_500_000),
    ("crumb", 1_200, 1_500_000),
    ("bluebonnet", 2_500, 1_000_000),
    ("taproom", 1_500, 2_000_000),
];

/// The payroll period run for the bookkeeping office, and its pay date.
pub const PAY_COMPANY: &str = "bluebonnet";
pub const PAY_START: &str = "2026-11-16";
pub const PAY_DATE: &str = "2026-12-04";

/// Runs it all, at 18:00 on the scenario's last day (local replica only).
/// Who does the owner's part: the owner locally; on staging, where nobody
/// signs as the owner, the runner, a Global Admin with every owner power
/// (decision 0086, #676).
fn boss(d: &dyn Driver) -> &'static str {
    if d.moves_clock() {
        OWNER
    } else {
        RUNNER
    }
}

/// `slug`, with the owner standing in as [`boss`].
fn who<'a>(d: &dyn Driver, slug: &'a str) -> &'a str {
    if slug == OWNER {
        boss(d)
    } else {
        slug
    }
}

/// Staging (#676): the parts of [`fill`] the staging catch-up has no copy of,
/// each skipped once it is there, so the catch-up can run again. Petty cash,
/// customers, time off and the reconciliation have their own catch-up steps;
/// time fixes need the local run's punches.
pub(super) fn fill_live(d: &dyn Driver, o: &mut Outcome) {
    if !o.loading().any(|c| c.key == "lotus") {
        return;
    }
    let mut s = Vec::new();
    let st = &mut s;
    keep_going(d, st, "directives", || {
        let sent: Vec<DirectiveView> = ok("directives", read(d, boss(d), "directives", ()));
        if !sent.iter().any(|x| x.text == DIRECTIVES[0].2) {
            directives(d, o);
        }
    });
    keep_going(d, st, "announcements", || {
        let said: Vec<AnnouncementView> =
            ok("announcements", read(d, boss(d), "announcements", ()));
        if !said.iter().any(|x| x.title == ANNOUNCEMENTS[0].2) {
            announcements(d, o);
        }
    });
    let programs = || -> Vec<TrainingSummaryView> {
        ok(
            "training programs",
            read(d, boss(d), "training_programs", ()),
        )
    };
    keep_going(d, st, "training", || {
        if !programs().iter().any(|x| x.title == PROGRAMS[0].2) {
            training(d, o);
        }
    });
    keep_going(d, st, "company rules", || {
        if !programs()
            .iter()
            .any(|x| x.title == "Company rules and tips policy")
        {
            company_rules(d, o);
        }
    });
    keep_going(d, st, "Home targets", || {
        let set: Vec<HomeTargetView> = ok("home targets", read(d, boss(d), "home_targets", ()));
        if set.is_empty() {
            targets(d, o);
        }
    });
    keep_going(d, st, "payroll", || {
        if !o.loading().any(|c| c.key == PAY_COMPANY) {
            return;
        }
        let company = o.companies[PAY_COMPANY];
        let look = |d: &dyn Driver| -> ApiResult<PayrollDashboardView> {
            read(
                d,
                boss(d),
                "payroll_dashboard",
                (company, PAY_START.to_string()),
            )
        };
        // No pay schedule yet: set them, as the local run does first.
        let dash = match look(d) {
            Ok(v) => v,
            Err(_) => {
                pay_schedules(d, o);
                ok("payroll dashboard", look(d))
            }
        };
        if dash.status.is_none() && !dash.lines.is_empty() {
            payroll(d, o);
        }
    });
    all_went(s);
}

pub(super) fn fill(d: &dyn Driver, o: &mut Outcome, b: &mut Books) {
    pay_schedules(d, o);
    time_off(d, o);
    time_fixes(d, o, b);
    directives(d, o);
    announcements(d, o);
    training(d, o);
    company_rules(d, o);
    reconcile(d, o, b);
    petty_cash(d, o);
    customers(d, o);
    targets(d, o);
    payroll(d, o);
}

/// Every company pays twice a month; approved paid time off goes into payroll,
/// so the schedule comes first.
fn pay_schedules(d: &dyn Driver, o: &mut Outcome) {
    for c in o.loading().collect::<Vec<_>>() {
        ok::<()>(
            "the owner sets the pay schedule",
            call(
                d,
                boss(d),
                "set_pay_schedule",
                (SetPayScheduleRequest {
                    company_id: o.companies[c.key],
                    schedule: PaySchedule {
                        kind: PayScheduleKind::Semimonthly,
                        anchor_date: None,
                    },
                },),
            ),
        );
        o.count("pay schedules", 1);
    }
}

fn time_off(d: &dyn Driver, o: &mut Outcome) {
    for &(slug, kind, first, last, hours, note, approve) in TIME_OFF {
        let id: u64 = ok(
            "a technician asks for time off",
            call(
                d,
                slug,
                "request_time_off",
                (TimeOffRequestInput {
                    minutes_per_day: hours * 60,
                    first_day: first.into(),
                    last_day: last.into(),
                    kind,
                    note: note.into(),
                },),
            ),
        );
        o.count("time off asked", 1);
        if approve {
            let manager = manager_of(person(slug).place.expect("place"));
            ok::<()>(
                "the manager approves time off",
                call(
                    d,
                    manager,
                    "decide_time_off_request",
                    (id, true, String::new()),
                ),
            );
            o.count("time off approved", 1);
        }
    }
}

fn time_fixes(d: &dyn Driver, o: &mut Outcome, b: &mut Books) {
    for &(slug, place, day, from, to, reason, sent_back) in TIME_FIXES {
        let job = job_at(d, o, b, slug, place);
        let id: u64 = ok(
            "someone asks to add a shift they forgot to clock",
            call(
                d,
                slug,
                "request_time_fix",
                (TimeFixInput {
                    entry_id: None,
                    job_id: Some(job),
                    start_ns: Some(at(day, from.0, from.1)),
                    end_ns: Some(at(day, to.0, to.1)),
                    reason: reason.into(),
                },),
            ),
        );
        o.count("time fixes asked", 1);
        if let Some(note) = sent_back {
            ok::<()>(
                "the manager sends a time fix back",
                call(
                    d,
                    manager_of(place),
                    "decide_time_fix",
                    (id, false, Some(note.to_string())),
                ),
            );
        }
    }
}

fn directives(d: &dyn Driver, o: &mut Outcome) {
    // On staging the run's day moves on: a due date already past is a week out.
    let today = bos_core::localtime::local_date(d.now_ns(), TZ);
    for &(place, to, text, due, answer) in DIRECTIVES {
        let due = if due < today.as_str() {
            super::add_days(&today, 7)
        } else {
            due.to_string()
        };
        let id: u64 = ok(
            "the owner sends a manager a directive",
            call(
                d,
                boss(d),
                "send_directive",
                (NewDirectiveRequest {
                    kind: DirectiveKind::Directive,
                    recipient: d.principal(to).to_text(),
                    node_id: o.places[place],
                    record: None,
                    text: text.into(),
                    due_date: due,
                },),
            ),
        );
        o.count("directives sent", 1);
        if let Some(a) = answer {
            ok::<()>(
                "the manager answers the directive",
                call(d, to, "answer_directive", (id, a.to_string())),
            );
            o.count("directives answered", 1);
        }
    }
}

fn announcements(d: &dyn Driver, o: &mut Outcome) {
    for &(from, places, title, body, until, readers) in ANNOUNCEMENTS {
        let draft = AnnouncementDraft {
            id: None,
            title: title.into(),
            body: body.into(),
            ask_read: true,
            // No email or phone here: the run has no mail service.
            notify: false,
            show_until: until.into(),
            audience: AudienceView {
                companies: vec![],
                places: places.iter().map(|p| o.places[p]).collect(),
                job_titles: vec![],
            },
        };
        let id: u64 = ok(
            "an announcement is saved",
            call(d, who(d, from), "save_announcement", (draft,)),
        );
        ok::<u32>(
            "the announcement is sent",
            call(d, who(d, from), "send_announcement", (id,)),
        );
        o.count("announcements sent", 1);
        for &who in readers {
            let r: ApiResult<()> = call(d, who, "read_announcement", (id,));
            // On staging a reader whose directory record isn't linked to
            // their sign-in has no copy to confirm; locally everyone does.
            if r.is_err() && !d.moves_clock() {
                continue;
            }
            ok::<()>("someone confirms they read it", r);
            o.count("announcements read", 1);
        }
    }
}

/// Training programs on board 107 (#625): (publisher, places, title, step).
pub const PROGRAMS: &[(&str, &[&str], &str, &str)] = &[
    (
        OWNER,
        &["plano", "frisco"],
        "Tool cleaning and disinfection",
        "Clean and disinfect every reusable tool after each client.",
    ),
    (
        "tina-vo",
        &["plano"],
        "Front desk: booking and checkout",
        "Check the client in, confirm the service and take payment.",
    ),
];

fn training(d: &dyn Driver, o: &mut Outcome) {
    for &(from, places, title, text) in PROGRAMS {
        let plan = TrainingPlanView {
            title: title.into(),
            audience: AudienceView {
                companies: vec![],
                places: places.iter().map(|p| o.places[p]).collect(),
                job_titles: vec![],
            },
            due_new_days: Some(7),
            due_fixed: None,
            repeat_months: (from == OWNER).then_some(12),
            steps: vec![TrainingStepView {
                kind: TrainingStepKind::Read,
                title: title.into(),
                body: text.into(),
                file_id: None,
                url: None,
                minutes: 5,
                pass_mark: 0,
                max_tries: 0,
                questions: vec![],
                doc_id: None,
            }],
        };
        let id: u64 = ok(
            "a training program is saved",
            call(
                d,
                who(d, from),
                "save_training_program",
                (None::<u64>, plan),
            ),
        );
        // No email or phone here: the run has no mail service.
        let n: u32 = ok(
            "the training program is published",
            call(
                d,
                who(d, from),
                "publish_training_program",
                (id, false, false),
            ),
        );
        o.count("training programs published", 1);
        o.count("training copies", n as u64);
    }
}

/// Version 9 (#645): the owner's company rules for Plano and Frisco end with
/// signing Lotus Petal's tips policy, and Jessica does it on her phone. She
/// signed that version already (version 8), so it isn't signed twice.
fn company_rules(d: &dyn Driver, o: &mut Outcome) {
    use organization::hr_docs_api::HrDocView;
    let docs: Vec<HrDocView> = ok(
        "documents",
        read(d, boss(d), "hr_docs", (o.companies["lotus"],)),
    );
    let Some(tips) = docs.iter().find(|x| x.name == "Tips policy") else {
        return;
    };
    let step = |kind, title: &str, body: &str, doc_id| TrainingStepView {
        kind,
        title: title.into(),
        body: body.into(),
        file_id: None,
        url: None,
        minutes: 3,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id,
    };
    let plan = TrainingPlanView {
        title: "Company rules and tips policy".into(),
        audience: AudienceView {
            companies: vec![],
            places: ["plano", "frisco"].iter().map(|p| o.places[p]).collect(),
            job_titles: vec![],
        },
        due_new_days: Some(7),
        due_fixed: None,
        repeat_months: None,
        steps: vec![
            step(
                TrainingStepKind::Read,
                "Company rules",
                "Be on time, keep your station clean and treat every client with respect.",
                None,
            ),
            step(
                TrainingStepKind::Read,
                "Sign the tips policy",
                "",
                Some(tips.id),
            ),
        ],
    };
    let id: u64 = ok(
        "the owner saves the company rules",
        call(d, boss(d), "save_training_program", (None::<u64>, plan)),
    );
    let n: u32 = ok(
        "the company rules are published",
        call(d, boss(d), "publish_training_program", (id, false, false)),
    );
    o.count("training programs published", 1);
    o.count("training copies", n as u64);
    let mine: Vec<MyTrainingView> = ok("my training", read(d, "jessica-lam", "my_training", ()));
    let Some(copy) = mine.iter().find(|c| c.program_id == id) else {
        return;
    };
    ok::<TrainingCopyView>(
        "Jessica reads the company rules",
        call(d, "jessica-lam", "training_step_done", (copy.id, 0u32)),
    );
    ok::<TrainingCopyView>(
        "Jessica signs the tips policy step",
        call(
            d,
            "jessica-lam",
            "sign_training_step",
            (copy.id, 1u32, "Jessica Lam".to_string()),
        ),
    );
    o.count("training steps signed", 1);
}

/// What November's statement ends at: the opening deposit plus every line the
/// bank sent through November, its monthly fees included.
fn statement_end(b: &Books, company: &str) -> i64 {
    let lines: i64 = b
        .bank
        .iter()
        .filter(|l| l.company == company && l.date.as_str() <= "2026-11-30")
        .map(|l| l.cents)
        .sum();
    // One fee a month, September to November.
    OPENING_CAPITAL_CENTS as i64 + lines - 3 * BANK_FEE_CENTS
}

fn reconcile(d: &dyn Driver, o: &mut Outcome, b: &Books) {
    for c in o.loading().collect::<Vec<_>>() {
        let banks: Vec<BankAccountView> = ok(
            "bank accounts",
            read(d, "priya-nair", "list_bank_accounts", (o.companies[c.key],)),
        );
        let bank = banks[0].id;
        super::tick_what_the_statement_shows(d, bank, "2026-11");
        ok::<BankReconciliationView>(
            "the accountant agrees November to the statement",
            call(
                d,
                "priya-nair",
                "prepare_bank_reconciliation",
                (
                    bank,
                    "2026-11".to_string(),
                    statement_end(b, c.key),
                    None::<u64>,
                ),
            ),
        );
        ok::<BankReconciliationView>(
            "the finance controller signs November off",
            call(
                d,
                "morgan-ellis",
                "sign_off_bank_reconciliation",
                (bank, "2026-11".to_string()),
            ),
        );
        o.count("bank months signed off", 1);
    }
}

fn petty_cash(d: &dyn Driver, o: &mut Outcome) {
    for &(place, top_up, counted) in PETTY_CASH {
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

fn customers(d: &dyn Driver, o: &mut Outcome) {
    for &(place, first, last, email, phone, marketing) in CUSTOMERS {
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

fn targets(d: &dyn Driver, o: &mut Outcome) {
    for &(company, margin, floor) in TARGETS {
        if !o.loading().any(|c| c.key == company) {
            continue;
        }
        ok::<()>(
            "the owner sets a margin target and cash floor",
            call(
                d,
                boss(d),
                "set_home_target",
                (HomeTargetView {
                    node_id: o.companies[company],
                    target_margin_bp: Some(margin),
                    cash_floor_cents: Some(floor),
                },),
            ),
        );
        o.count("home targets", 1);
    }
}

/// Twice a month for the bookkeeping office: the owner approves the second
/// half of November, marks it sent to the payroll provider, imports the
/// provider's register and posts it on the pay date.
fn payroll(d: &dyn Driver, o: &mut Outcome) {
    let company = o.companies[PAY_COMPANY];
    ok::<u64>(
        "the owner approves the pay period",
        call(
            d,
            boss(d),
            "approve_pay_period",
            (ApprovePayPeriodRequest {
                company_id: company,
                start: PAY_START.into(),
                leave_out: vec![],
            },),
        ),
    );
    ok::<()>(
        "the owner marks payroll submitted",
        call(
            d,
            boss(d),
            "mark_pay_period_submitted",
            (company, PAY_START.to_string()),
        ),
    );
    let dash: PayrollDashboardView = ok(
        "payroll dashboard",
        read(
            d,
            boss(d),
            "payroll_dashboard",
            (company, PAY_START.to_string()),
        ),
    );
    // Each person's approved time and what the provider paid for it.
    let mut rows = Vec::new();
    for p in staff_at("houston") {
        let pid = o.people[p.slug];
        let (regular, overtime) = dash
            .lines
            .iter()
            .filter(|l| l.person_id == pid)
            .fold((0i64, 0i64), |(r, t), l| {
                (r + l.regular_minutes, t + l.overtime_minutes)
            });
        if regular + overtime == 0 {
            continue;
        }
        let provider_id = format!("BB-{:03}", 100 + rows.len() + 1);
        ok::<()>(
            "the owner sets the person's payroll employee ID",
            call(
                d,
                boss(d),
                "set_payroll_provider_id",
                (SetPayrollProviderIdRequest {
                    company_id: company,
                    person_id: pid,
                    provider_id: Some(provider_id.clone()),
                },),
            ),
        );
        let gross = (regular as u64 * p.pay_cents + overtime as u64 * p.pay_cents * 3 / 2) / 60;
        let employee_taxes = gross * 1_765 / 10_000;
        let deductions = gross * 3 / 100;
        rows.push(PayrollRegisterRow {
            provider_id,
            gross_cents: gross,
            cash_tips_cents: 0,
            paycheck_tips_cents: 0,
            reimbursement_cents: 0,
            employee_taxes_cents: employee_taxes,
            employer_taxes_cents: gross * 765 / 10_000,
            deductions_cents: deductions,
            net_cents: gross - employee_taxes - deductions,
            cash_pay_cents: 0,
            minutes: Some((regular + overtime) as u64),
            period_start: Some(PAY_START.into()),
            period_end: Some("2026-11-30".into()),
        });
    }
    assert!(!rows.is_empty(), "no approved time for the pay period");
    let people = rows.len() as u64;
    ok::<PayrollImportView>(
        "the owner imports the provider's register",
        call(
            d,
            boss(d),
            "import_payroll_register",
            (ImportPayrollRegisterRequest {
                company_id: company,
                start: PAY_START.into(),
                file_name: "register-2026-11-16.csv".into(),
                file_sha256: "5c".repeat(32),
                rows,
            },),
        ),
    );
    ok::<u64>(
        "the owner posts payroll",
        call(
            d,
            boss(d),
            "post_payroll_register",
            (PostPayrollRegisterRequest {
                company_id: company,
                start: PAY_START.into(),
                pay_date: PAY_DATE.into(),
            },),
        ),
    );
    o.count("pay periods posted", 1);
    o.count("pay stubs", people);
}
