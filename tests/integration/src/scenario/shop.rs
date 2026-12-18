//! Version 3 of the scenario (#555): what the consumer shops do every day
//! besides selling. Managers plan and publish each week's shifts and staff
//! clock in and out against them (Team hours, #535); each shop's drawer is
//! counted blind every night and its deposit bag goes to the bank (#92); HR
//! moves a technician between salons (#524); managers start next year's budget
//! from this year and the owner decides (#541).
//!
//! Everything is drawn from its own random stream ([`Books::shift_rng`]), so
//! these flows don't shift the sales, bills and claims of earlier versions more
//! than the new company does.

use std::collections::BTreeMap;

use organization::api::*;
use organization::moves_api::*;
use organization::people_api::*;
use organization::schedule_api::*;
use organization::time_api::*;

use super::data::*;
use super::driver::{call, read, Driver};
use super::{add_days, at, day_of_week, ok, Books, Outcome, Pay, OWNER};

/// Float left in every drawer for the next morning ($200).
pub const FLOAT_CENTS: i64 = 20_000;

/// Drawer closes more than $10 off, on purpose: (place, day, difference, note).
/// The owner reviews each the next morning.
pub const BIG_DIFFERENCES: &[(&str, &str, i64, &str)] = &[
    (
        "frisco",
        "2026-10-17",
        -2_350,
        "Gave change for a $50 as if it were a $100",
    ),
    (
        "greenville",
        "2026-11-21",
        1_500,
        "A customer left cash for a tab we had already closed on card",
    ),
];

/// What a person's clock should show in Team hours, worked out by the scenario.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Tally {
    pub shifts: u32,
    pub on_time: u32,
    pub late: u32,
    pub no_shows: u32,
    /// Minutes worked in each Monday-to-Sunday week, by its Monday.
    pub weeks: BTreeMap<String, u64>,
}

impl Tally {
    /// Over 40 hours in each week.
    pub fn overtime_minutes(&self) -> u64 {
        self.weeks.values().map(|m| m.saturating_sub(40 * 60)).sum()
    }
}

/// A clock-in or clock-out waiting for its minute of the day.
#[derive(Clone, Debug)]
pub enum Punch {
    In {
        slug: &'static str,
        place: &'static str,
    },
    Out {
        slug: &'static str,
    },
}

fn monday_of(date: &str) -> String {
    add_days(date, -day_of_week(date))
}

/// The shop is open that day (a Thanksgiving closing for the salons).
pub fn open_on(sells: Sells, date: &str) -> bool {
    !(sells == Sells::Salon && date == THANKSGIVING)
        && !(sells == Sells::Bar && day_of_week(date) == 0)
}

pub const THANKSGIVING: &str = "2026-11-26";

/// The person whose first two shifts start a second inside and a second past
/// the 5-minute grace, so the boundary is pinned.
pub const GRACE_EDGE: &str = "mai-nguyen";

/// Queues the day's clock-ins and clock-outs for every shop shift, and tallies
/// what Team hours should show for them.
pub(super) fn queue_punches(o: &mut Outcome, b: &mut Books, date: &str, until: &str) {
    if date < SHIFTS_FROM || date > until {
        return;
    }
    let dow = day_of_week(date);
    for c in COMPANIES.iter().filter(|c| c.sells.is_shop()) {
        if !open_on(c.sells, date) {
            continue;
        }
        for p in c.places {
            for person in staff_on(p.key, date) {
                let Some((start, end)) = shift_for(person, c.sells, dow) else {
                    continue;
                };
                let t = o.team.entry(person.slug).or_default();
                t.shifts += 1;
                let rng = &mut b.shift_rng;
                // Seconds after the shift's start. The grace counts a clock-in
                // up to and including 5:00 after the start as on time; every
                // call also moves the replica's clock a hair, so the edge
                // person clocks in a second either side of it.
                let offset: i64 = if person.slug == GRACE_EDGE && t.shifts <= 2 {
                    if t.shifts == 1 {
                        299
                    } else {
                        301
                    }
                } else {
                    match rng.range(0, 99) {
                        0..=1 => {
                            t.no_shows += 1;
                            continue;
                        }
                        2..=9 => rng.range(6, 25) as i64 * 60,
                        10..=15 => 4 * 60,
                        _ => (rng.range(0, 11) as i64 - 8) * 60,
                    }
                };
                if offset < 300 {
                    t.on_time += 1;
                } else {
                    t.late += 1;
                }
                let in_s = start as i64 * 60 + offset;
                let out_s = (end as i64 + rng.range(0, 20) as i64 - 5) * 60;
                *t.weeks.entry(monday_of(date)).or_default() += ((out_s - in_s) / 60) as u64;
                let in_ns = at(date, 0, 0) + in_s as u64 * 1_000_000_000;
                let out_ns = at(date, 0, 0) + out_s as u64 * 1_000_000_000;
                b.punches.push((
                    in_ns,
                    Punch::In {
                        slug: person.slug,
                        place: p.key,
                    },
                ));
                b.punches.push((out_ns, Punch::Out { slug: person.slug }));
            }
        }
    }
    b.punches.sort_by_key(|(t, _)| *t);
}

/// Moves the clock to `when`, clocking people in and out on the way.
pub(super) fn step_to(d: &dyn Driver, o: &mut Outcome, b: &mut Books, when: u64) {
    while b.punches.first().is_some_and(|(t, _)| *t <= when) {
        let (t, punch) = b.punches.remove(0);
        d.clock_to(t);
        match punch {
            Punch::In { slug, place } => {
                let job = job_at(d, o, b, slug, place);
                ok::<u64>(
                    &format!("{slug} clocks in for the shift"),
                    call(d, slug, "clock_in", (job, None::<u64>)),
                );
            }
            Punch::Out { slug } => {
                ok::<()>(
                    &format!("{slug} clocks out"),
                    call(
                        d,
                        slug,
                        "clock_out",
                        (ClockOutRequest {
                            tag: TimeTag {
                                client_id: None,
                                project: None,
                            },
                            cash_tips_cents: 0,
                            note: None,
                            device_time_ns: None,
                        },),
                    ),
                );
                o.count("shop clock-ins", 1);
            }
        }
    }
    d.clock_to(when);
}

/// The person's job at a place (from their own Time screen), kept.
pub(super) fn job_at(
    d: &dyn Driver,
    o: &Outcome,
    b: &mut Books,
    slug: &'static str,
    place: &'static str,
) -> u64 {
    if let Some(j) = b.jobs.get(&(slug, place)) {
        return *j;
    }
    let mine: MyTimeView = ok(
        "my_time",
        read(
            d,
            slug,
            "my_time",
            (
                d.now_ns() - 86_400_000_000_000,
                d.now_ns() + 86_400_000_000_000,
            ),
        ),
    );
    let job = mine
        .places
        .iter()
        .find(|p| p.place_id == o.places[place])
        .unwrap_or_else(|| panic!("{slug} has no job at {place}"))
        .job_id;
    b.jobs.insert((slug, place), job);
    job
}

/// The manager plans a shift. A missing or expired license (version 11) is
/// a warning the manager confirms, as on the schedule screen.
pub(super) fn plan_shift(d: &dyn Driver, manager: &str, shift: ShiftInputView) -> u64 {
    let first: ApiResult<u64> = call(d, manager, "save_shift", (shift.clone(),));
    match first {
        Err(ApiError::Invalid(m)) if m.starts_with("license:") => ok(
            "manager confirms a shift past a license warning",
            call(
                d,
                manager,
                "save_shift",
                (ShiftInputView {
                    confirm_license: Some(true),
                    ..shift
                },),
            ),
        ),
        r => ok("manager plans a shift", r),
    }
}

/// Friday: each shop manager plans next week's shifts and publishes them.
pub fn plan_week(d: &dyn Driver, o: &mut Outcome, monday: &str, until: &str) {
    for c in COMPANIES.iter().filter(|c| c.sells.is_shop()) {
        for p in c.places {
            let manager = manager_of(p.key);
            let mut planned = 0;
            for i in 0..7 {
                let date = add_days(monday, i);
                if date.as_str() > until || !open_on(c.sells, &date) {
                    continue;
                }
                for person in staff_on(p.key, &date) {
                    let Some((start, end)) = shift_for(person, c.sells, i) else {
                        continue;
                    };
                    plan_shift(
                        d,
                        manager,
                        ShiftInputView {
                            id: None,
                            place_id: o.places[p.key],
                            person_id: o.people[person.slug],
                            day: date.clone(),
                            start_min: start,
                            end_min: end,
                            confirm_license: None,
                        },
                    );
                    planned += 1;
                }
            }
            if planned > 0 {
                ok::<u32>(
                    "manager publishes the week",
                    call(
                        d,
                        manager,
                        "publish_schedule",
                        (o.places[p.key], monday.to_string()),
                    ),
                );
                o.count("shifts published", planned);
            }
        }
    }
}

/// Each shop manager adds the counter drawer with its float.
pub fn add_drawers(d: &dyn Driver, o: &mut Outcome) {
    for c in o
        .loading()
        .filter(|c| c.sells.is_shop())
        .collect::<Vec<_>>()
    {
        for p in c.places {
            let have: Vec<CashDrawerView> = ok(
                "cash drawers",
                read(
                    d,
                    manager_of(p.key),
                    "list_cash_drawers",
                    (Some(o.places[p.key]),),
                ),
            );
            if !have.is_empty() {
                continue;
            }
            ok::<u64>(
                "manager adds the counter drawer",
                call(
                    d,
                    manager_of(p.key),
                    "save_cash_drawer",
                    (CashDrawerInput {
                        id: None,
                        unit_id: o.places[p.key],
                        name: "Front counter".into(),
                        float_cents: FLOAT_CENTS,
                    },),
                ),
            );
        }
    }
}

/// Keys, uniforms, cards and equipment (#586, version 5 at the salons;
/// version 11 everywhere): each manager adds what their place hands out and
/// gives it to whoever has it; the manager keeps the supplies card. Skipped
/// where a place already has items, so a later run adds nothing.
pub fn hand_out_items(d: &dyn Driver, o: &mut Outcome) {
    use organization::holdings_api::{HeldItemInput, HeldItemKind, HeldItemView};
    for c in o.loading().collect::<Vec<_>>() {
        for (n_place, p) in c.places.iter().enumerate() {
            let manager = manager_of(p.key);
            let place = o.places[p.key];
            let have: Vec<HeldItemView> =
                ok("held items", read(d, manager, "held_items", (place, false)));
            if !have.is_empty() {
                continue;
            }
            let mut given = 0;
            let mut give = |kind: HeldItemKind,
                            label: String,
                            value_cents: u64,
                            serial: Option<String>,
                            last4: Option<&str>,
                            to: &str| {
                let item: u64 = ok(
                    "manager adds an item",
                    call(
                        d,
                        manager,
                        "save_held_item",
                        (HeldItemInput {
                            id: None,
                            place_id: place,
                            kind,
                            label,
                            value_cents: Some(value_cents),
                            serial,
                            card_last4: last4.map(str::to_string),
                        },),
                    ),
                );
                ok::<u64>(
                    "manager hands it out",
                    call(d, manager, "give_held_item", (item, o.people[to])),
                );
                given += 1;
            };
            let staff = staff_at(p.key);
            let serial = |tag: &str, n: usize| Some(format!("{tag}-{}{:02}", p.key.len() * 7, n));
            match c.sells {
                Sells::Salon => {
                    give(
                        HeldItemKind::Card,
                        "Supplies card".into(),
                        2_500,
                        None,
                        Some("4821"),
                        manager,
                    );
                    for (n, s) in staff.iter().enumerate() {
                        if n == 0 {
                            give(
                                HeldItemKind::Key,
                                "Front door key".into(),
                                2_500,
                                None,
                                None,
                                s.slug,
                            );
                        }
                        give(
                            HeldItemKind::Uniform,
                            format!("Apron ({})", s.name),
                            2_500,
                            None,
                            None,
                            s.slug,
                        );
                    }
                }
                Sells::Bakery => {
                    give(
                        HeldItemKind::Card,
                        "Supplies card".into(),
                        2_500,
                        None,
                        Some(["3307", "5590"][n_place % 2]),
                        manager,
                    );
                    give(
                        HeldItemKind::Key,
                        "Walk-in cooler key".into(),
                        1_500,
                        None,
                        None,
                        manager,
                    );
                    give(
                        HeldItemKind::Equipment,
                        "Stand mixer, 20 quart".into(),
                        465_000,
                        serial("HM20", 1),
                        None,
                        manager,
                    );
                    for (n, s) in staff.iter().enumerate() {
                        if n == 0 {
                            give(
                                HeldItemKind::Key,
                                "Back door key".into(),
                                1_500,
                                None,
                                None,
                                s.slug,
                            );
                        }
                        give(
                            HeldItemKind::Uniform,
                            format!("Chef coat ({})", s.name),
                            4_200,
                            None,
                            None,
                            s.slug,
                        );
                    }
                }
                Sells::Bar => {
                    give(
                        HeldItemKind::Key,
                        "Liquor cage key".into(),
                        1_500,
                        None,
                        None,
                        manager,
                    );
                    give(
                        HeldItemKind::Equipment,
                        "Card reader".into(),
                        29_900,
                        serial("CR", 1),
                        None,
                        manager,
                    );
                    for (n, s) in staff.iter().enumerate() {
                        if n == 0 {
                            give(
                                HeldItemKind::Key,
                                "Front door key".into(),
                                1_500,
                                None,
                                None,
                                s.slug,
                            );
                        }
                        give(
                            HeldItemKind::Uniform,
                            format!("Bar apron ({})", s.name),
                            2_800,
                            None,
                            None,
                            s.slug,
                        );
                    }
                }
                Sells::Services => {
                    give(
                        HeldItemKind::Card,
                        "Company card".into(),
                        0,
                        None,
                        Some("7716"),
                        manager,
                    );
                    for (n, s) in staff.iter().enumerate() {
                        give(
                            HeldItemKind::Key,
                            format!("Office key fob ({})", s.name),
                            3_500,
                            None,
                            None,
                            s.slug,
                        );
                        give(
                            HeldItemKind::Equipment,
                            format!("Laptop ({})", s.name),
                            149_900,
                            serial("LT", n + 1),
                            None,
                            s.slug,
                        );
                    }
                }
            }
            o.count("items handed out", given);
        }
    }
}

/// Version 6 (#588): each salon company keeps a tips policy for every job
/// title, and its staff sign it on their phones with their typed name.
pub fn sign_documents(d: &dyn Driver, o: &mut Outcome) {
    use organization::hr_docs_api::{
        HrDocInput, HrDocKind, HrDocState, HrDocView, PersonHrDocView,
    };
    for c in o
        .loading()
        .filter(|c| c.sells == Sells::Salon)
        .collect::<Vec<_>>()
    {
        let company = o.companies[c.key];
        // HR looks and writes: on staging nobody signs as the owner (#676).
        let have: Vec<HrDocView> = ok("documents", read(d, "linh-tran", "hr_docs", (company,)));
        if !have.is_empty() {
            continue;
        }
        let doc: u64 = ok(
            "HR adds the tips policy",
            call(
                d,
                "linh-tran",
                "save_hr_doc",
                (HrDocInput {
                    id: None,
                    company_id: company,
                    name: "Tips policy".into(),
                    kind: HrDocKind::Sign,
                    archived: false,
                    title_ids: vec![],
                },),
            ),
        );
        ok::<u64>(
            "HR publishes the tips policy",
            call(
                d,
                "linh-tran",
                "publish_hr_doc",
                (
                    doc,
                    format!(
                        "{} tips policy\n\nCard tips are paid with the next payroll. \
                         Cash tips are yours; report them when you clock out.",
                        c.name
                    ),
                ),
            ),
        );
        for p in c.places {
            for s in staff_at(p.key) {
                let mine: Vec<PersonHrDocView> =
                    ok("my documents", read(d, s.slug, "my_hr_docs", ()));
                for m in mine
                    .iter()
                    .filter(|m| m.doc_id == doc && m.state == HrDocState::ToDo)
                {
                    ok::<u64>(
                        &format!("{} signs the tips policy", s.name),
                        call(
                            d,
                            s.slug,
                            "sign_hr_doc",
                            (m.version_id.expect("published"), s.name.to_string()),
                        ),
                    );
                    o.count("documents signed", 1);
                }
            }
        }
    }
}

/// After the day's sales file: the manager counts the drawer blind. Most
/// counts are right or a little off; [`BIG_DIFFERENCES`] wait for the owner.
/// The bag (counted less the float) is deposited the next day.
pub(super) fn close_drawer(
    d: &dyn Driver,
    o: &mut Outcome,
    b: &mut Books,
    company: &'static str,
    place: &'static str,
    date: &str,
    cash_cents: i64,
) {
    let drawers: Vec<CashDrawerView> = ok(
        "cash drawers",
        read(
            d,
            manager_of(place),
            "list_cash_drawers",
            (Some(o.places[place]),),
        ),
    );
    let drawer = drawers[0].id;
    let big = BIG_DIFFERENCES
        .iter()
        .find(|(p, day, _, _)| *p == place && *day == date);
    let diff = match big {
        Some((_, _, diff, _)) => *diff,
        None => match b.shift_rng.range(0, 9) {
            0..=6 => 0,
            n => (b.shift_rng.range(5, 900) as i64) * if n == 9 { 1 } else { -1 },
        },
    };
    let expected = FLOAT_CENTS + cash_cents;
    let close: CashCloseView = ok(
        "manager counts the drawer blind",
        call(
            d,
            manager_of(place),
            "close_cash_drawer",
            (
                drawer,
                date.to_string(),
                expected + diff,
                big.map(|(_, _, _, note)| (*note).to_string())
                    .unwrap_or_default(),
            ),
        ),
    );
    assert_eq!(
        close.expected_cents, expected,
        "{place} {date}: the drawer expects the day's cash sales plus the float"
    );
    let e = o.expected.entry(company).or_default();
    if big.is_some() {
        b.closes_to_review.push(close.id);
    } else {
        // Up to $10 posts by itself to cash over and short.
        e.post("6950", "1050", -diff);
    }
    let bag = close.bag.expect("a bag over the float");
    assert_eq!(bag.amount_cents, cash_cents + diff);
    e.post("1090", "1050", bag.amount_cents);
    b.bank.push(super::BankLine {
        company,
        date: add_days(date, 1),
        cents: bag.amount_cents,
        pay: Pay::Bag(bag.id),
        what: "DEPOSIT BRANCH 0412".into(),
    });
    o.count("drawer closes", 1);
}

/// 8:15: the owner accepts yesterday's big drawer differences; each posts to
/// cash over and short then.
pub(super) fn review_closes(d: &dyn Driver, o: &mut Outcome, b: &mut Books) {
    for id in std::mem::take(&mut b.closes_to_review) {
        let c: CashCloseView = ok(
            "owner reviews a drawer more than $10 off",
            call(
                d,
                OWNER,
                "review_cash_close",
                (id, "Talked it through with the manager".to_string()),
            ),
        );
        let company = company_of_place(
            COMPANIES
                .iter()
                .flat_map(|c| c.places)
                .find(|p| o.places[p.key] == c.unit_id)
                .expect("place")
                .key,
        )
        .key;
        o.expected
            .entry(company)
            .or_default()
            .post("6950", "1050", -c.difference_cents);
        o.count("drawer closes reviewed", 1);
    }
}

/// HR moves the technician to the other salon from a later Monday.
pub fn move_technician(d: &dyn Driver, o: &mut Outcome) {
    let person: PersonView = ok(
        "person",
        read(d, "linh-tran", "get_person", (o.people[MOVE.slug],)),
    );
    let job = person
        .jobs
        .iter()
        .find(|j| j.location_id == Some(o.places[MOVE.from]))
        .expect("job at the old salon")
        .id;
    ok::<u64>(
        "HR moves a technician to another salon",
        call(
            d,
            "linh-tran",
            "move_person",
            (MoveRequest {
                job_id: job,
                company_id: o.companies[company_of_place(MOVE.to).key],
                location_id: Some(o.places[MOVE.to]),
                first_day: MOVE.first_day.into(),
                job_title_id: None,
                manager_id: Some(o.people[manager_of(MOVE.to)]),
                reason: Some(MOVE.reason.into()),
            },),
        ),
    );
    o.count("moves", 1);
}

/// The place whose budget the owner sends back, with the note.
pub const BUDGET_SENT_BACK: (&str, &str) = (
    "richardson",
    "Rent goes up in March; add it before I approve",
);

/// Early December: every shop manager starts next year's budget from this
/// year plus 5%, and submits it; the owner approves all but one.
pub fn plan_next_year(d: &dyn Driver, o: &mut Outcome) {
    let mut submitted = Vec::new();
    for c in COMPANIES.iter().filter(|c| c.sells.is_shop()) {
        for p in c.places {
            let manager = manager_of(p.key);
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
            submitted.push((p.key, id));
        }
    }
    for (place, id) in submitted {
        let back = place == BUDGET_SENT_BACK.0;
        ok::<()>(
            "owner decides a budget",
            call(
                d,
                OWNER,
                "decide_budget",
                (
                    id,
                    !back,
                    if back { BUDGET_SENT_BACK.1 } else { "" }.to_string(),
                ),
            ),
        );
        o.count(
            if back {
                "budgets sent back"
            } else {
                "budgets approved"
            },
            1,
        );
    }
}

/// The finance controller saves one what-if for the owner: a third Golden
/// Crumb in Houston next spring, half paid with a loan.
pub fn save_what_if(d: &dyn Driver, o: &mut Outcome) {
    use organization::scenarios_api::{FundingView, LeverView};
    ok::<u64>(
        "finance controller saves a what-if",
        call(
            d,
            "morgan-ellis",
            "save_scenario",
            (
                None::<u64>,
                o.companies["crumb"],
                "Third Golden Crumb in Houston Heights".to_string(),
                vec![LeverView::OpenLocation {
                    name: "Golden Crumb Houston Heights".into(),
                    start_month: 4,
                    ramp_months: 6,
                    monthly_revenue_cents: 6_500_000,
                    monthly_cost_cents: 5_200_000,
                    upfront_cents: 18_000_000,
                    funding: FundingView {
                        loan_cents: 9_000_000,
                        rate_bp: 800,
                        term_months: 60,
                    },
                }],
            ),
        ),
    );
    o.count("what-ifs saved", 1);
}

/// The review cycle HR starts at year end (#536). Reviews open with a self
/// review task for each person and a review task for their reviewer. The text
/// of a review is sealed in the browser with vetKeys, so the scenario writes
/// none (a follow-up can seal text the way the browser does).
pub const REVIEW_CYCLE: &str = "Fall 2026";

pub fn start_reviews(d: &dyn Driver, o: &mut Outcome) {
    use organization::perf_reviews_api::{PerfCycleInput, PerfCycleStarted};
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
                self_due: "2026-12-14".into(),
                manager_due: "2026-12-21".into(),
                company_id: None,
            },),
        ),
    );
    o.count("reviews opened", u64::from(started.reviews));
}
