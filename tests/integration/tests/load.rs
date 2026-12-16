//! 500-person load test: one working day for a 10-location business, run on a
//! throwaway PocketIC replica (free; never staging).
//!
//! Ignored in the normal run. Build the organization canister first, then:
//!
//! ```sh
//! WASI_SDK_PATH=~/.cache/wasi-sdk scripts/build-organization.sh
//! cargo test -p integration-tests --test load --release -- --ignored --nocapture
//! UPDATE_LOAD_TEST=1 cargo test ...   # rewrites benchmarks/load-test.md
//! ```
//!
//! Setup (not measured): an owner, a company with 10 locations, an HR manager, an
//! accountant, a manager per location and staff to make 500 people, each in the
//! directory with a job. The measured day, per person:
//!
//! - staff: sign in (`whoami`, query), open Today (`tasks`, update), clock in and
//!   out; every tenth also files and submits a $40 expense claim;
//! - managers: Home, Tasks, the claims queue, approve their location's claims,
//!   the timesheet queue;
//! - owner, HR and accountant: Home and Tasks.
//!
//! The report lists update calls by method (instruction counts from the
//! canister's own `metrics`) and the cycles the day burned. Queries are free on
//! ICP, so only updates are priced. PocketIC charges like a 13-node application
//! subnet; see `docs/icp-playbook.md` for turning this into confidential-subnet cost.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::claims_api::*;
use organization::home_api::HomeView;
use organization::metrics_api::MetricsView;
use organization::people_api::*;
use organization::tasks_api::TaskView;
use organization::time_api::*;
use pocket_ic::PocketIc;
use std::time::Instant;

const PEOPLE: usize = 500;
const LOCATIONS: usize = 10;

fn grant(pic: &PocketIc, id: Principal, by: Principal, who: Principal, role: RoleKey, node: u64) {
    update::<ApiResult<u64>>(
        pic,
        id,
        by,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: who,
            role,
            node_id: node,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap_or_else(|e| panic!("grant {role:?}: {e:?}"));
}

fn add_person(
    pic: &PocketIc,
    id: Principal,
    hr: Principal,
    name: &str,
    company: u64,
    location: Option<u64>,
    who: Principal,
) {
    update::<ApiResult<u64>>(
        pic,
        id,
        hr,
        "save_person",
        (PersonInputView {
            id: None,
            display_name: name.into(),
            work_email: None,
            work_phone: None,
            principal: Some(who.to_text()),
            personal: None,
            first_job: Some(JobInputView {
                id: None,
                person_id: 0,
                company_id: company,
                location_id: location,
                job_title_id: None,
                manager_id: None,
                start_date: "2020-01-06".into(),
                end_date: None,
                pay_type: PayTypeKey::Hourly,
                remote: None,
            }),
        },),
    )
    .unwrap_or_else(|e| panic!("save_person {name}: {e:?}"));
}

struct Org {
    pic: PocketIc,
    id: Principal,
    owner: Principal,
    hr: Principal,
    accountant: Principal,
    managers: Vec<(Principal, u64)>,
    staff: Vec<(Principal, u64)>,
}

fn setup() -> Org {
    let pic = new_pic();
    let controller = test_controller();
    let wasm = std::env::var("LOAD_WASM")
        .map(|p| std::fs::read(p).unwrap())
        .unwrap_or_else(|_| built_wasm("organization"));
    let id = install(&pic, controller, wasm);
    // Setup makes hundreds of calls as the owner and HR at one moment; the
    // per-person limits (0057) still run, just with room for that.
    relax_call_limits(&pic, controller, id);
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Load Test Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let company = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let locations: Vec<u64> = (0..LOCATIONS)
        .map(|i| {
            update::<ApiResult<u64>>(
                &pic,
                id,
                owner,
                "create_unit",
                (NewUnit {
                    legal_entity_id: company,
                    kind: NodeKindKey::Location,
                    name: format!("Location {i}"),
                    time_zone: "America/Chicago".into(),
                    address: None,
                },),
            )
            .unwrap()
        })
        .collect();
    let (hr, accountant) = (user("hr"), user("accountant"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, accountant, RoleKey::Accountant, company);
    add_person(&pic, id, owner, "Hana HR", company, None, hr);
    add_person(&pic, id, hr, "Avery Accountant", company, None, accountant);
    let managers: Vec<(Principal, u64)> = locations
        .iter()
        .enumerate()
        .map(|(i, &loc)| {
            let m = user(&format!("manager-{i}"));
            grant(&pic, id, owner, m, RoleKey::LocationManager, loc);
            add_person(&pic, id, hr, &format!("Manager {i}"), company, Some(loc), m);
            (m, loc)
        })
        .collect();
    let staff_count = PEOPLE - 3 - managers.len();
    let staff: Vec<(Principal, u64)> = (0..staff_count)
        .map(|i| {
            let s = user(&format!("staff-{i}"));
            let loc = locations[i % LOCATIONS];
            grant(&pic, id, owner, s, RoleKey::Staff, loc);
            add_person(&pic, id, hr, &format!("Staff {i}"), company, Some(loc), s);
            (s, loc)
        })
        .collect();
    Org {
        pic,
        id,
        owner,
        hr,
        accountant,
        managers,
        staff,
    }
}

fn metrics(o: &Org) -> MetricsView {
    query::<ApiResult<MetricsView>>(&o.pic, o.id, o.owner, "metrics", ()).expect("metrics")
}

/// Calls, errors and instructions per update method, as the canister counts them.
fn method_totals(m: &MetricsView) -> std::collections::BTreeMap<String, (u64, u64, u64, u64)> {
    m.methods
        .iter()
        .map(|s| {
            (
                s.method.clone(),
                (s.calls, s.errors, s.instructions_total, s.instructions_max),
            )
        })
        .collect()
}

fn with_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[test]
#[ignore = "load test: run on demand (see the file header)"]
fn five_hundred_people_work_a_day() {
    let started = Instant::now();
    let o = setup();
    let setup_secs = started.elapsed().as_secs_f64();
    let before = method_totals(&metrics(&o));
    let cycles_before = o.pic.cycle_balance(o.id);
    let day = Instant::now();
    let mut queries = 0u64;

    // Staff: sign in, open Today, clock in.
    let mut jobs = Vec::new();
    for &(s, _) in &o.staff {
        query::<ApiResult<Me>>(&o.pic, o.id, s, "whoami", ()).unwrap();
        query::<ApiResult<Vec<TaskView>>>(&o.pic, o.id, s, "task_inbox", ()).unwrap();
        let now = o.pic.get_time().as_nanos_since_unix_epoch();
        let mine = query::<ApiResult<MyTimeView>>(
            &o.pic,
            o.id,
            s,
            "my_time",
            (now - 86_400_000_000_000, now + 86_400_000_000_000),
        )
        .unwrap();
        queries += 3;
        let job = mine.places[0].job_id;
        update::<ApiResult<u64>>(&o.pic, o.id, s, "clock_in", (job, None::<u64>)).unwrap();
        jobs.push(job);
    }
    // Managers and the office open Home and Tasks.
    let office = [o.owner, o.hr, o.accountant];
    for who in office.iter().copied().chain(o.managers.iter().map(|m| m.0)) {
        query::<ApiResult<Me>>(&o.pic, o.id, who, "whoami", ()).unwrap();
        query::<ApiResult<HomeView>>(&o.pic, o.id, who, "home_view", ()).unwrap();
        query::<ApiResult<Vec<TaskView>>>(&o.pic, o.id, who, "task_inbox", ()).unwrap();
        queries += 3;
    }
    // Every tenth staff member files a $40 claim (no receipt needed under $75).
    for (i, &(s, loc)) in o.staff.iter().enumerate().filter(|(i, _)| i % 10 == 0) {
        let cats =
            query::<ApiResult<Vec<ClaimCategoryView>>>(&o.pic, o.id, s, "claim_categories", (loc,))
                .unwrap();
        queries += 1;
        let claim = update::<ApiResult<u64>>(
            &o.pic,
            o.id,
            s,
            "save_claim",
            (ClaimInputView {
                id: None,
                location_id: loc,
                spent_on: "2020-02-03".into(),
                vendor: format!("Supply Store {i}"),
                amount_cents: 4_000,
                account_id: cats[0].account_id,
                client_id: None,
                note: None,
                file_id: None,
            },),
        )
        .unwrap();
        update::<ApiResult<ClaimView>>(&o.pic, o.id, s, "submit_claim", (claim,)).unwrap();
    }
    // Managers work their queues.
    for &(m, _) in &o.managers {
        let waiting =
            update::<ApiResult<Vec<ClaimView>>>(&o.pic, o.id, m, "claims_to_review", ()).unwrap();
        for c in waiting {
            update::<ApiResult<ClaimView>>(&o.pic, o.id, m, "approve_claim", (c.id,)).unwrap();
        }
        update::<ApiResult<Vec<TimesheetDetailView>>>(&o.pic, o.id, m, "timesheets_to_approve", ())
            .unwrap();
        query::<ApiResult<Vec<TimeEntryView>>>(&o.pic, o.id, m, "clocked_in", ()).unwrap();
        queries += 1;
    }
    // Staff clock out at the end of the day.
    o.pic.advance_time(std::time::Duration::from_secs(8 * 3600));
    for &(s, _) in &o.staff {
        update::<ApiResult<()>>(
            &o.pic,
            o.id,
            s,
            "clock_out",
            (ClockOutRequest {
                tag: TimeTag::default(),
                cash_tips_cents: 0,
                note: None,
                device_time_ns: None,
            },),
        )
        .unwrap();
    }
    let day_secs = day.elapsed().as_secs_f64();
    let cycles = cycles_before.saturating_sub(o.pic.cycle_balance(o.id));
    let after = method_totals(&metrics(&o));

    // Background work: the next 24 hours with nobody using the app, ticking
    // every 15 minutes so each timer (Square, bank feeds, Home metrics, task
    // reminders, digest, email) fires as it would on ICP.
    let idle_before = o.pic.cycle_balance(o.id);
    for _ in 0..96 {
        o.pic.advance_time(std::time::Duration::from_secs(15 * 60));
        o.pic.tick();
        o.pic.tick();
    }
    let idle = idle_before.saturating_sub(o.pic.cycle_balance(o.id));
    let timer_rows: Vec<(String, u64, u64)> = method_totals(&metrics(&o))
        .into_iter()
        .filter_map(|(m, (calls, _, total, _))| {
            let (c0, _, t0, _) = after.get(&m).copied().unwrap_or_default();
            (calls > c0).then(|| (m, calls - c0, total - t0))
        })
        .collect();

    let mut rows: Vec<(String, u64, u64, u64, u64)> = after
        .iter()
        .filter_map(|(m, &(calls, errors, total, max))| {
            let (c0, e0, t0, _) = before.get(m).copied().unwrap_or_default();
            (calls > c0).then(|| (m.clone(), calls - c0, errors - e0, total - t0, max))
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.3));
    let calls: u64 = rows.iter().map(|r| r.1).sum();
    let instructions: u64 = rows.iter().map(|r| r.3).sum();

    let mut md = String::new();
    md.push_str("# Load test: 500 people, one working day\n\n");
    md.push_str("From `tests/integration/tests/load.rs` on PocketIC (charges like a 13-node application subnet). ");
    md.push_str("Refresh with `UPDATE_LOAD_TEST=1` (see the file header). How to read it: [icp-playbook.md](../docs/icp-playbook.md#5-measuring-cost).\n\n");
    md.push_str(&format!(
        "People: {PEOPLE} ({LOCATIONS} locations, {} staff, {} managers, owner, HR, accountant). Update calls: {calls}; queries (free): {queries}. Cycles burned by the day: {}. Instructions in update calls: {} (average {} per call).\n\n",
        o.staff.len(),
        o.managers.len(),
        with_commas(cycles as u64),
        with_commas(instructions),
        with_commas(instructions / calls.max(1)),
    ));
    md.push_str("| Update method | Calls | Errors | Average instructions | Max | Share of instructions |\n|---|---:|---:|---:|---:|---:|\n");
    for (m, c, e, t, max) in &rows {
        md.push_str(&format!(
            "| `{m}` | {c} | {e} | {} | {} | {:.0}% |\n",
            with_commas(t / c.max(&1)),
            with_commas(*max),
            *t as f64 * 100.0 / instructions.max(1) as f64
        ));
    }
    md.push_str(&format!(
        "\nBackground work over the next 24 hours with nobody signed in (timers, ticked every 15 minutes): {} cycles.\n",
        with_commas(idle as u64)
    ));
    if !timer_rows.is_empty() {
        md.push_str("\n| Timer work | Runs | Instructions |\n|---|---:|---:|\n");
        for (m, c, t) in &timer_rows {
            md.push_str(&format!("| `{m}` | {c} | {} |\n", with_commas(*t)));
        }
    }
    println!("{md}");
    println!("setup {setup_secs:.1}s, day {day_secs:.1}s");
    for (m, _, e, _, _) in &rows {
        assert_eq!(*e, 0, "{m} returned errors");
    }
    let _ = &o.hr;
    if std::env::var_os("UPDATE_LOAD_TEST").is_some() {
        std::fs::write(repo_root().join("benchmarks/load-test.md"), md).unwrap();
    }
}
