//! Version 11 (#676): what keeps the shops running besides selling, so the
//! screens for it have something to show.
//!
//! - **Joining and leaving**: three new hires approved and waiting to open
//!   their invites, one hire waiting for HR, and a server at the bar who
//!   resigned with two weeks' notice.
//! - **Licenses**: each company's license types (a person's license, required
//!   by job titles, and a place's permit), every current holder's license, one
//!   due within a month, one place permit expired and one bartender's missing.
//!   The types are plain data here ([`LICENSE_TYPES`]), so they follow the app
//!   when license types change.
//! - **Repeating bills**: each place's rent from the first of next month, the
//!   bookkeeping office's software, a bakery's weekly dairy order for half a
//!   year and a bar's weekly order paused for the holidays.
//!
//! Keys, uniforms and equipment are handed out with the drawers
//! ([`super::shop::hand_out_items`]).
//!
//! Everything is dated from the day it runs and looks first, so it runs the
//! same on the local replica (at 18:00 on [`super::END_DAY`]) and in the
//! staging catch-up, and a second run adds nothing.

use bos_core::localtime;
use organization::api::*;
use organization::bills_api::*;
use organization::hiring_api::*;
use organization::licenses_api::*;

use super::data::*;
use super::driver::{call, read, Driver};
use super::{accounts, add_days, all_went, job_titles, keep_going, ok, Outcome, Rng, SEED};

/// The server who resigns, and how many days after the run her last day is.
pub const LEAVER: &str = "kayla-moss";
pub const LEAVER_NOTICE_DAYS: i64 = 14;
const LEAVER_REASON: &str = "Resigned: moving to Austin for school";

/// New hires: (place, name, job title, pay per hour in cents, HR approves,
/// start in days from the run).
pub const HIRES: &[(&str, &str, &str, u64, bool, i64)] = &[
    ("frisco", "Vy Hoang", "Nail technician", 1_650, true, 14),
    ("deep-ellum", "Marisol Vega", "Barista", 1_450, true, 10),
    ("fort-worth", "Caleb Price", "Server", 1_000, true, 21),
    ("houston", "Jordan Blake", "Bookkeeper", 2_600, false, 28),
];

/// License types: (company, name, issuer, number prefix, job titles that need
/// it; none for a place permit, which every place of the company needs).
pub const LICENSE_TYPES: &[(&str, &str, &str, &str, &[&str])] = &[
    (
        "lotus",
        "Texas manicurist license",
        "Texas Department of Licensing and Regulation",
        "MN",
        &["Nail technician"],
    ),
    (
        "lotus",
        "Texas esthetician license",
        "Texas Department of Licensing and Regulation",
        "ES",
        &["Spa therapist"],
    ),
    (
        "lotus",
        "Salon establishment license",
        "Texas Department of Licensing and Regulation",
        "SE",
        &[],
    ),
    (
        "crumb",
        "Food handler card",
        "Texas Department of State Health Services",
        "FH",
        &["Baker", "Barista"],
    ),
    (
        "crumb",
        "Certified food manager",
        "Texas Department of State Health Services",
        "FM",
        &["Bakery manager"],
    ),
    (
        "crumb",
        "Food establishment permit",
        "City health department",
        "FE",
        &[],
    ),
    (
        "taproom",
        "TABC seller-server certificate",
        "Texas Alcoholic Beverage Commission",
        "SS",
        &["Bartender", "Server", "Bar manager"],
    ),
    (
        "taproom",
        "TABC mixed beverage permit",
        "Texas Alcoholic Beverage Commission",
        "MB",
        &[],
    ),
    (
        "bluebonnet",
        "QuickBooks ProAdvisor certification",
        "Intuit",
        "QB",
        &["Bookkeeper"],
    ),
];

/// Whose license runs out within a month (a reminder is due).
pub const LICENSE_DUE_SOON: &str = "mai-nguyen";
/// Who has no license on file yet (the Licenses screen lists it as missing).
pub const LICENSE_MISSING: &str = "luis-herrera";
/// The place whose permit ran out (the owner's to renew).
pub const PERMIT_EXPIRED: &str = "richardson";

/// Runs every step for the companies this run covers.
pub(super) fn fill(d: &dyn Driver, o: &mut Outcome) {
    let today = localtime::local_date(d.now_ns(), TZ);
    let mut rng = Rng::new(SEED ^ 0x0676);
    let mut s = Vec::new();
    let st = &mut s;
    keep_going(d, st, "joining", || joining(d, o, &today));
    keep_going(d, st, "leaving", || leaving(d, o, &today));
    keep_going(d, st, "licenses", || licenses(d, o, &mut rng, &today));
    keep_going(d, st, "repeating bills", || repeating_bills(d, o, &today));
    keep_going(d, st, "loans", || loans(d, o, &today));
    keep_going(d, st, "open shifts", || shifts_ahead(d, o, &today));
    all_went(s);
}

/// Open shifts and availability (#676; the screens #596 and #597 added): at
/// each shop, the manager posts an open Saturday shift and one of their staff
/// asks for it, and the manager sets that person's availability (Sundays off,
/// at most 32 hours a week). Skipped at a place that has an open shift ahead.
fn shifts_ahead(d: &dyn Driver, o: &mut Outcome, today: &str) {
    use organization::availability_api::{AvailabilityDay, AvailabilityInput};
    use organization::shift_requests_api::{OpenShiftView, ShiftAskInput, ShiftSlotInput};
    // The Saturday at least two days out (Monday is 0).
    let mut day = add_days(today, 2);
    while super::day_of_week(&day) != 5 {
        day = add_days(&day, 1);
    }
    for c in o
        .loading()
        .filter(|c| c.sells.is_shop())
        .collect::<Vec<_>>()
    {
        let (start_min, end_min): (u16, u16) = match c.sells {
            Sells::Salon => (600, 1080),
            Sells::Bakery => (390, 750),
            _ => (960, 1410),
        };
        for p in c.places {
            let place = o.places[p.key];
            let manager = manager_of(p.key);
            let open: Vec<OpenShiftView> =
                ok("open shifts", read(d, manager, "open_shifts_at", (place,)));
            if !open.is_empty() {
                continue;
            }
            let id: u64 = ok(
                "the manager posts an open shift",
                call(
                    d,
                    manager,
                    "post_open_shift",
                    (ShiftSlotInput {
                        place_id: place,
                        day: day.clone(),
                        start_min,
                        end_min,
                        note: Some("Busy Saturday: one more pair of hands".into()),
                    },),
                ),
            );
            o.count("open shifts posted", 1);
            let Some(s) = staff_at(p.key).into_iter().find(|s| s.slug != LEAVER) else {
                continue;
            };
            let asked: ApiResult<u64> = call(
                d,
                s.slug,
                "ask_for_shift",
                (ShiftAskInput::Open {
                    open_shift_id: id,
                    note: Some("I can take it".into()),
                },),
            );
            // On staging someone whose directory record isn't linked to their
            // sign-in can't ask; locally everyone can.
            if asked.is_ok() || d.moves_clock() {
                ok::<u64>("staff ask for the open shift", asked);
                o.count("open shifts asked for", 1);
            }
            let mut days = vec![AvailabilityDay::Any; 6];
            days.push(AvailabilityDay::Off);
            ok::<u64>(
                "the manager sets when they can work",
                call(
                    d,
                    manager,
                    "set_availability",
                    (
                        o.people[s.slug],
                        AvailabilityInput {
                            effective_from: today.into(),
                            days,
                            max_week_min: Some(32 * 60),
                            open_alerts: true,
                            note: Some("School on Sundays".into()),
                        },
                    ),
                ),
            );
            o.count("availability set", 1);
        }
    }
}

/// The business's loans (Accounting › Loans, #676): an equipment loan for the
/// taproom's draft system and a bank line of credit, entered by the owner. Skipped once any loan is there. (name, lender, balance, limit,
/// rate in basis points, monthly payment, pays for, years left.)
pub type Loan = (
    &'static str,
    &'static str,
    u64,
    Option<u64>,
    u32,
    u64,
    &'static str,
    i64,
);
pub const LOANS: &[Loan] = &[
    (
        "Draft system equipment loan",
        "Trinity Valley Bank",
        4_200_000,
        None,
        725,
        131_000,
        "Lone Star Taproom's draft lines and walk-in cooler",
        3,
    ),
    (
        "Business line of credit",
        "Prairie Commercial Bank",
        1_500_000,
        Some(5_000_000),
        950,
        25_000,
        "Seasonal inventory and payroll gaps",
        1,
    ),
];

fn loans(d: &dyn Driver, o: &mut Outcome, today: &str) {
    if !o.loading().any(|c| c.key == "taproom") {
        return;
    }
    // Loans are the business's (planning at the top): the owner locally, the
    // runner (a Global Admin) on staging.
    let by = if d.moves_clock() {
        super::OWNER
    } else {
        RUNNER
    };
    let have: Vec<LoanView> = ok("loans", read(d, by, "list_loans", ()));
    if !have.is_empty() {
        return;
    }
    for &(name, lender, balance, limit, rate_bp, payment, pays_for, years) in LOANS {
        let ends = format!(
            "{}{}",
            today[0..4].parse::<i64>().expect("year") + years,
            &today[4..]
        );
        ok::<u64>(
            "the owner adds a loan",
            call(
                d,
                by,
                "save_loan",
                (LoanView {
                    id: None,
                    name: name.into(),
                    lender: lender.into(),
                    balance_cents: balance,
                    credit_limit_cents: limit,
                    variable_rate: limit.is_some(),
                    ends_on: Some(ends),
                    pays_for: pays_for.into(),
                    archived: false,
                    terms: vec![LoanTermsView {
                        effective_on: today.into(),
                        rate_bp,
                        payment_cents: Some(payment),
                    }],
                },),
            ),
        );
        o.count("loans", 1);
    }
}

fn joining(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let titles = job_titles(d);
    let origin = d.app_origin();
    for &(place, name, title, pay_cents, approve, start_in) in HIRES {
        let company = company_of_place(place);
        if !o.loading().any(|c| c.key == company.key) {
            continue;
        }
        let have: Vec<HireRequestView> = ok(
            "hire requests",
            read(d, "linh-tran", "hire_requests", (o.companies[company.key],)),
        );
        if let Some(h) = have.iter().find(|h| h.display_name == name) {
            // A stopped run may have asked but not approved yet.
            if approve && h.status == HireStatus::Submitted {
                approve_hire(d, o, name, h.id, &origin);
            }
            continue;
        }
        let manager = manager_of(place);
        let hire: u64 = ok(
            &format!("{manager} asks to hire {name}"),
            call(
                d,
                manager,
                "request_hire",
                (HireRequestInput {
                    company_id: o.companies[company.key],
                    location_id: Some(o.places[place]),
                    person_id: None,
                    display_name: name.into(),
                    email: None,
                    job_title_id: titles.get(&title.to_lowercase()).copied(),
                    role: RoleKey::Staff,
                    pay_type: PayTypeKey::Hourly,
                    pay_cents,
                    start_date: add_days(today, start_in),
                },),
            ),
        );
        o.count("hires asked", 1);
        if approve {
            approve_hire(d, o, name, hire, &origin);
        }
    }
}

/// HR approves; on staging, where the job titles may be the owner's own with
/// other pay ranges, pay outside the range goes to the runner, a Global Admin
/// with the owner's powers (0086), as it would go to the owner.
fn approve_hire(d: &dyn Driver, o: &mut Outcome, name: &str, hire: u64, origin: &str) {
    let r: ApiResult<HireApproved> =
        call(d, "linh-tran", "approve_hire", (hire, origin.to_string()));
    let r = match r {
        Err(ApiError::Denied(m)) if !d.moves_clock() && m.contains("owner approves") => {
            call(d, RUNNER, "approve_hire", (hire, origin.to_string()))
        }
        other => other,
    };
    ok::<HireApproved>(&format!("HR approves hiring {name}"), r);
    o.count("hires approved", 1);
}

fn leaving(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let place = person(LEAVER).place.expect("place");
    if !o.loading().any(|c| c.key == company_of_place(place).key) {
        return;
    }
    let r: ApiResult<u64> = call(
        d,
        manager_of(place),
        "record_last_day",
        (LastDayRequest {
            person_id: o.people[LEAVER],
            last_day: add_days(today, LEAVER_NOTICE_DAYS),
            reason: LEAVER_REASON.into(),
            leave_type: Some(LeaveType::Resigned),
        },),
    );
    match r {
        Ok(_) => o.count("last days recorded", 1),
        // A later run: her job has ended or its last day is in already.
        Err(ApiError::Invalid(_)) => {}
        Err(e) => panic!("scenario step failed: the manager records a last day: {e:?}"),
    }
}

fn licenses(d: &dyn Driver, o: &mut Outcome, rng: &mut Rng, today: &str) {
    let titles = job_titles(d);
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let have: Vec<LicenseTypeView> = ok(
            "license types",
            read(d, "linh-tran", "license_types", (company,)),
        );
        if !have.is_empty() {
            continue;
        }
        for &(_, name, issuer, prefix, needed_by) in LICENSE_TYPES.iter().filter(|t| t.0 == c.key) {
            let for_place = needed_by.is_empty();
            let type_id: u64 = ok(
                "HR adds a license type",
                call(
                    d,
                    "linh-tran",
                    "save_license_type",
                    (LicenseTypeInput {
                        id: None,
                        company_id: company,
                        name: name.into(),
                        for_place,
                        title_ids: needed_by
                            .iter()
                            .map(|t| titles[&t.to_lowercase()])
                            .collect(),
                        place_ids: if for_place {
                            c.places.iter().map(|p| o.places[p.key]).collect()
                        } else {
                            vec![]
                        },
                        archived: false,
                        for_business: None,
                        any_of: None,
                        group: Some(
                            if for_place {
                                "Place permits"
                            } else {
                                "Professional"
                            }
                            .into(),
                        ),
                        issuer: Some(issuer.into()),
                        short_name: None,
                        expires: None,
                        valid_months: Some(24),
                        remind_days: None,
                        renew_note: None,
                        photo: None,
                        ask_issued_on: None,
                    },),
                ),
            );
            o.count("license types", 1);
            // (person, place, expiry) for every holder.
            let mut holders: Vec<(Option<u64>, Option<u64>, String)> = Vec::new();
            if for_place {
                for p in c.places {
                    let expires = if p.key == PERMIT_EXPIRED {
                        add_days(today, -12)
                    } else {
                        add_days(today, rng.range(120, 360) as i64)
                    };
                    holders.push((None, Some(o.places[p.key]), expires));
                }
            } else {
                for p in PEOPLE.iter().filter(|p| {
                    needed_by.contains(&p.title)
                        && p.place
                            .is_some_and(|pl| c.places.iter().any(|x| x.key == pl))
                        && p.slug != LICENSE_MISSING
                        && p.slug != LEAVER
                }) {
                    let expires = if p.slug == LICENSE_DUE_SOON {
                        add_days(today, 21)
                    } else {
                        add_days(today, rng.range(150, 720) as i64)
                    };
                    holders.push((Some(o.people[p.slug]), None, expires));
                }
            }
            for (person_id, place_id, expires) in holders {
                ok::<u64>(
                    "HR adds a license from the card",
                    call(
                        d,
                        "linh-tran",
                        "save_license",
                        (LicenseInput {
                            type_id,
                            person_id,
                            place_id,
                            issuer: issuer.into(),
                            number: format!("{prefix}-{}", rng.range(100_000, 999_999)),
                            expires_on: Some(expires),
                            file_id: None,
                            issued_on: None,
                            new_type: None,
                        },),
                    ),
                );
                o.count("licenses", 1);
            }
        }
    }
}

/// The first of the month after `today`.
fn next_month(today: &str) -> String {
    let (y, m): (i32, u32) = (today[0..4].parse().unwrap(), today[5..7].parse().unwrap());
    if m == 12 {
        format!("{}-01-01", y + 1)
    } else {
        format!("{y}-{:02}-01", m + 1)
    }
}

fn repeating_bills(d: &dyn Driver, o: &mut Outcome, today: &str) {
    let first = next_month(today);
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let have: Vec<BillRepeatView> = ok(
            "repeating bills",
            read(d, "priya-nair", "list_bill_repeats", (company,)),
        );
        if !have.is_empty() {
            continue;
        }
        let accounts = accounts(d, company);
        let vendors: Vec<VendorView> =
            ok("vendors", read(d, "priya-nair", "list_vendors", (company,)));
        let vendor = |name: &str| {
            vendors
                .iter()
                .find(|v| v.name == name)
                .and_then(|v| v.id)
                .expect("vendor")
        };
        let repeat = |o: &mut Outcome,
                      vendor_id: u64,
                      place: &str,
                      code: &str,
                      cents: u64,
                      every: RepeatEvery,
                      start_on: &str,
                      ends: RepeatEnds,
                      memo: &str| {
            let id: u64 = ok(
                "accountant sets up a repeating bill",
                call(
                    d,
                    "priya-nair",
                    "save_bill_repeat",
                    (NewBillRepeat {
                        legal_entity_id: company,
                        vendor_id,
                        unit_id: o.places[place],
                        memo: Some(memo.into()),
                        lines: vec![BillLineView {
                            account_id: accounts[code],
                            amount_cents: cents,
                            memo: None,
                        }],
                        every,
                        start_on: start_on.into(),
                        ends,
                    },),
                ),
            );
            o.count("repeating bills", 1);
            id
        };
        let landlord = if c.sells == Sells::Services {
            "Gulf Coast Office Suites"
        } else {
            "Prairie Commercial Properties"
        };
        for p in c.places {
            repeat(
                o,
                vendor(landlord),
                p.key,
                "6100",
                p.rent_cents,
                RepeatEvery::Month,
                &first,
                RepeatEnds::Never,
                &format!("Rent, {}", p.name),
            );
        }
        let place = c.places[0].key;
        match c.sells {
            Sells::Services => {
                repeat(
                    o,
                    vendor("LedgerCloud Software"),
                    place,
                    "6510",
                    34_900,
                    RepeatEvery::Month,
                    &add_days(&first, 14),
                    RepeatEnds::Never,
                    "LedgerCloud, 12 seats",
                );
            }
            Sells::Bakery => {
                repeat(
                    o,
                    vendor("Hill Country Dairy"),
                    place,
                    "5100",
                    28_500,
                    RepeatEvery::Week,
                    &add_days(today, 3),
                    RepeatEnds::After(26),
                    "Standing order: milk and cream",
                );
            }
            Sells::Bar => {
                let id = repeat(
                    o,
                    vendor("Trinity Beverage Distributors"),
                    place,
                    "5100",
                    82_000,
                    RepeatEvery::Week,
                    &add_days(today, 4),
                    RepeatEnds::Never,
                    "Standing order: kegs (holiday menu ordered by hand)",
                );
                ok::<()>(
                    "accountant pauses the weekly order",
                    call(
                        d,
                        "priya-nair",
                        "set_bill_repeat_state",
                        (id, RepeatAction::Pause),
                    ),
                );
            }
            Sells::Salon => {}
        }
    }
}
