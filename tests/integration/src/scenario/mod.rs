//! A real-world scenario for Business OS (#430): one owner's three companies,
//! six places and 23 people running three months of business (September to
//! November 2026) through the app's public methods, each step made by the
//! person who would make it in the app.
//!
//! - The cast lives in [`data`]; the day-by-day activity is generated from a
//!   fixed seed, so every run makes the same records and totals.
//! - [`load`] drives it through a [`driver::Driver`] (a local replica now; the
//!   network for the staging check in #431) and returns what it expects the
//!   books to show, worked out from its own data, for the checks in
//!   `tests/scenario.rs`.
//! - Bump [`SCENARIO_VERSION`] whenever the generated data changes, and update
//!   `docs/scenario.md`.

pub mod catchup;
pub mod check;
pub mod data;
pub mod driver;
pub mod extras;
pub mod net;
pub mod regulars;
pub mod shop;
pub mod upkeep;

use std::collections::BTreeMap;

use bos_core::localtime;
use organization::api::*;
use organization::bills_api::*;
use organization::books_api::*;
use organization::claims_api::*;
use organization::hiring_api::*;
use organization::invoices_api::*;
use organization::people_api::*;
use organization::time_api::*;

use data::*;
use driver::{call, read, Driver};

/// Version of the generated data. Bump it when the scenario changes.
pub const SCENARIO_VERSION: u32 = 12;
/// Seed of the day-by-day activity.
pub const SEED: u64 = 0x0431_2026_0901;
/// The organization's owner (the bootstrap identity, not a scenario key).
pub const OWNER: &str = "owner";

/// First and last day of activity.
pub const FIRST_DAY: &str = "2026-09-01";
pub const LAST_DAY: &str = "2026-11-30";
/// Setup happens the week before.
const SETUP_DAY: &str = "2026-08-24";
/// The day the run ends, after November's month-end work.
pub const END_DAY: &str = "2026-12-07";

/// Capital each company starts with, posted as an owner contribution.
const OPENING_CAPITAL_CENTS: u64 = 2_000_000;

/// A small deterministic generator (SplitMix64), so the scenario needs no
/// outside crate and is the same on every machine.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A whole number in `lo..=hi`.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next_u64() % (hi - lo + 1)
    }
    /// True `pct` percent of the time.
    pub fn chance(&mut self, pct: u64) -> bool {
        self.next_u64() % 100 < pct
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next_u64() % items.len() as u64) as usize]
    }
}

/// What the scenario expects a company's books to show at the end of November,
/// as debit minus credit by account code.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    pub by_code: BTreeMap<&'static str, i64>,
}

impl Expected {
    fn post(&mut self, debit: &'static str, credit: &'static str, cents: i64) {
        *self.by_code.entry(debit).or_default() += cents;
        *self.by_code.entry(credit).or_default() -= cents;
    }
}

/// What a run made, for the checks and the report.
#[derive(Default, Debug)]
pub struct Outcome {
    pub root: u64,
    /// Company key to id.
    pub companies: BTreeMap<&'static str, u64>,
    /// Place key to id.
    pub places: BTreeMap<&'static str, u64>,
    /// Person slug to person id.
    pub people: BTreeMap<&'static str, u64>,
    /// Company key to its expected November-end balances.
    pub expected: BTreeMap<&'static str, Expected>,
    /// Counts of what was done, by kind, for the run report.
    pub counts: BTreeMap<&'static str, u64>,
    /// What Team hours should show for each shop person with shifts.
    pub team: BTreeMap<&'static str, shop::Tally>,
    /// On staging, the companies whose quarter this run loads: `None` for
    /// every company; otherwise only the ones a staging organization doesn't
    /// have yet (#555), so an earlier version's data is never doubled.
    pub only: Option<Vec<&'static str>>,
}

impl Outcome {
    /// The companies this run loads.
    pub fn loading(&self) -> impl Iterator<Item = &'static Company> + '_ {
        COMPANIES
            .iter()
            .filter(|c| self.only.as_ref().is_none_or(|k| k.contains(&c.key)))
    }
}

impl Outcome {
    fn count(&mut self, what: &'static str, n: u64) {
        *self.counts.entry(what).or_default() += n;
    }
}

/// Unwraps an `ApiResult`, naming the step that failed.
fn ok<T>(step: &str, r: ApiResult<T>) -> T {
    r.unwrap_or_else(|e| panic!("scenario step failed: {step}: {e:?}"))
}

/// Local clock time on `date` at `hour:minute`, as UTC ns.
pub fn at(date: &str, hour: u64, minute: u64) -> u64 {
    let midnight = bos_core::hiring::local_midnight_ns(date, TZ).expect("date");
    midnight + (hour * 3600 + minute * 60) * 1_000_000_000
}

/// Staging (#676): runs one step and, if it stops, notes why and lets the
/// next step run, so one run loads everything it can and names every step
/// that stopped. Locally a stop fails the test at once.
pub(crate) fn keep_going(d: &dyn Driver, stopped: &mut Vec<String>, name: &str, f: impl FnOnce()) {
    if d.moves_clock() {
        f();
        return;
    }
    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let msg = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        eprintln!("step stopped: {name}: {msg}");
        stopped.push(format!("{name}: {msg}"));
    }
}

/// Fails the run after [`keep_going`] steps if any stopped.
pub(crate) fn all_went(stopped: Vec<String>) {
    if !stopped.is_empty() {
        panic!("steps stopped: {}", stopped.join("; "));
    }
}

pub(crate) fn day_of_week(date: &str) -> i64 {
    // 0 = Monday ... 6 = Sunday.
    localtime::weekday(localtime::day_number(date).expect("date"))
}

pub(crate) fn add_days(date: &str, n: i64) -> String {
    localtime::add_days(date, n).expect("date")
}

fn period_of(date: &str) -> u32 {
    date[0..4].parse::<u32>().unwrap() * 100 + date[5..7].parse::<u32>().unwrap()
}

/// The person's role covers this company (for picking who acts).
fn place_id(o: &Outcome, key: &str) -> u64 {
    o.places[key]
}

/// Runs the whole scenario. The organization must exist with `OWNER` as its owner.
pub fn load(d: &dyn Driver) -> Outcome {
    load_until(d, LAST_DAY)
}

/// The scenario with the shops' daily activity (sales, drawers, shifts,
/// claims, bills) carried on to `until` (YYYY-MM-DD, after [`LAST_DAY`]), so a
/// local replica opened today has this week's numbers. Everything up to
/// [`LAST_DAY`] is the same as [`load`]; only [`load`] is checked against
/// pinned counts and balances.
pub fn load_until(d: &dyn Driver, until: &str) -> Outcome {
    load_with_history(d, None, until)
}

/// The last day of history: July, so August to November (the months the
/// balance checks read) hold only the quarter.
pub const HISTORY_UNTIL: &str = "2026-07-31";

/// [`load_until`], with the shops' sales files (and their regulars) from `from`
/// to [`HISTORY_UNTIL`] loaded first (#676), so Insights and loyalty have years
/// behind them. History posts sales journals only, all before August 2026, so
/// the quarter's balance checks (August to November activity) and the bank
/// don't move; it adds no drawers, bank lines or bills.
pub fn load_with_history(d: &dyn Driver, from: Option<&str>, until: &str) -> Outcome {
    assert!(until >= LAST_DAY, "the quarter runs at least to {LAST_DAY}");
    let mut o = Outcome::default();
    let mut rng = Rng::new(SEED);
    let origin = d.app_origin();

    // ---- Week before: the owner adds the runner as Admin ------------------
    d.clock_to(at(SETUP_DAY, 9, 0));
    let nodes: Vec<NodeView> = ok("list_nodes", read(d, OWNER, "list_nodes", ()));
    o.root = nodes
        .iter()
        .find(|n| n.parent_id.is_none())
        .expect("organization root")
        .id;
    ok::<u64>(
        "owner grants the runner Admin",
        call(
            d,
            OWNER,
            "grant_access",
            (GrantRequest {
                custom_role_id: None,
                principal: d.principal(RUNNER),
                role: RoleKey::Admin,
                node_id: o.root,
                mode: AccessMode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        ),
    );
    // Admin grants start after 24 hours.
    let day = add_days(SETUP_DAY, 1);
    d.clock_to(at(&day, 10, 0));
    setup_business(d, &mut o);
    hire_everyone(d, &mut o, &origin, &day);
    setup_money(d, &mut o);
    if let Some(from) = from {
        history(d, &mut o, from);
    }

    run_quarter(d, &mut o, &mut rng, &origin, until);
    o
}

/// The shops' past sales files, `from` to [`HISTORY_UNTIL`] (see
/// [`load_with_history`]). Its own generator, so the quarter after it is the
/// same as without history.
/// Staging (#676): the shops' sales files and their regulars from `from` to
/// [`HISTORY_UNTIL`], for every shop company whose quarter is in, skipping any
/// day a company has sales for already, so a stopped or second run adds
/// nothing twice. The owner approved 2026 only on staging (about $3).
pub fn history_live(d: &dyn Driver, from: &str) -> Outcome {
    history_live_until(d, from, HISTORY_UNTIL)
}

/// [`history_live`] to `until`. Staging also runs it for August to November
/// (#676): August had no sales anywhere, and the bar company's first load
/// stopped after September, so its October and November are filled the same
/// way; every day that has sales already is skipped.
pub fn history_live_until(d: &dyn Driver, from: &str, until: &str) -> Outcome {
    let mut o = Outcome::default();
    find_places(d, &mut o);
    let not_yet = not_loaded_yet(d, &o);
    let shops: Vec<&'static str> = COMPANIES
        .iter()
        .filter(|c| c.sells.is_shop() && !not_yet.contains(&c.key))
        .map(|c| c.key)
        .collect();
    let mut rng = Rng::new(SEED ^ 0x4849_5354);
    let mut b = Books::default();
    let mut date = from.to_string();
    while date.as_str() <= until {
        let missing: Vec<&'static str> = shops
            .iter()
            .copied()
            .filter(|k| {
                let c = COMPANIES.iter().find(|c| c.key == *k).expect("company");
                let v: Vec<organization::money_in::SalesDayView> = ok(
                    "sales days",
                    read(
                        d,
                        "morgan-ellis",
                        "list_sales_days",
                        (date.clone(), Some(o.places[c.places[0].key])),
                    ),
                );
                v.iter().all(|s| s.sales_cents == 0)
            })
            .collect();
        if !missing.is_empty() {
            o.only = Some(missing);
            sales_for_day_from(d, &mut o, &mut rng, &mut b, &date, false, from, false);
            sales_for_day_from(d, &mut o, &mut rng, &mut b, &date, true, from, false);
        }
        date = add_days(&date, 1);
    }
    let sales = o.counts.remove("sales").unwrap_or(0);
    o.count("history sales", sales);
    if let Some(v) = o.counts.remove("customer visits") {
        o.count("history customer visits", v);
    }
    o
}

fn history(d: &dyn Driver, o: &mut Outcome, from: &str) {
    let mut rng = Rng::new(SEED ^ 0x4849_5354);
    let expected = o.expected.clone();
    let mut b = Books::default();
    let mut date = from.to_string();
    while date.as_str() <= HISTORY_UNTIL {
        sales_for_day_from(d, o, &mut rng, &mut b, &date, false, from, false);
        sales_for_day_from(d, o, &mut rng, &mut b, &date, true, from, false);
        date = add_days(&date, 1);
    }
    o.expected = expected;
    let sales = o.counts.remove("sales").unwrap_or(0);
    o.count("history sales", sales);
    if let Some(v) = o.counts.remove("customer visits") {
        o.count("history customer visits", v);
    }
}

/// The staging run (#431) in the two stages the app's 24-hour waits divide it
/// into. The owner grants the runner Admin a day before [`Stage::Setup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The runner adds the companies, places, titles and business lines, and
    /// invites everyone.
    Setup,
    /// A day later, once the HR and posting roles have started: directory
    /// records, vendors and banks, the quarter's dated records, and today's
    /// clock-ins.
    Quarter,
}

/// Runs one stage of the scenario on an organization the runner is Admin of,
/// without moving the clock (see [`Driver::moves_clock`]).
pub fn load_live(d: &dyn Driver, stage: Stage) -> Outcome {
    load_live_only(d, stage, None)
}

/// Companies that have no bank account yet: an earlier version of the
/// scenario never loaded their quarter (#555). A company whose quarter is
/// there already is left alone, so its months, bills and statements aren't
/// doubled.
pub fn not_loaded_yet(d: &dyn Driver, o: &Outcome) -> Vec<&'static str> {
    COMPANIES
        .iter()
        .filter(|c| {
            let banks: ApiResult<Vec<BankAccountView>> =
                read(d, "priya-nair", "list_bank_accounts", (o.companies[c.key],));
            // Refused: the accountant's access there hasn't started yet.
            banks.is_err() || banks.is_ok_and(|b| b.is_empty())
        })
        .map(|c| c.key)
        .collect()
}

/// Whether the people who load a company can work there yet: access the
/// runner gives starts 24 hours later (#571), so a company set up less than a
/// day ago waits for the next run.
pub fn ready(d: &dyn Driver, o: &Outcome, company: &str) -> bool {
    let id = o.companies[company];
    let banks: ApiResult<Vec<BankAccountView>> = read(d, "priya-nair", "list_bank_accounts", (id,));
    let people: ApiResult<Vec<PersonView>> = read(d, "linh-tran", "list_people", (Some(id),));
    banks.is_ok() && people.is_ok()
}

/// [`load_live`], with the quarter stage limited to `only` companies instead
/// of the ones [`not_loaded_yet`] finds (tests use it to stand in for an
/// organization an earlier version loaded).
pub fn load_live_only(d: &dyn Driver, stage: Stage, only: Option<&[&'static str]>) -> Outcome {
    let mut o = Outcome::default();
    let origin = d.app_origin();
    match stage {
        Stage::Setup => {
            o.root = root(d);
            setup_business(d, &mut o);
            invite_everyone(d, &mut o, &origin);
        }
        Stage::Quarter => {
            find_places(d, &mut o);
            let (now, later): (Vec<&'static str>, Vec<&'static str>) = match only {
                Some(keys) => keys.to_vec(),
                None => not_loaded_yet(d, &o),
            }
            .into_iter()
            .partition(|k| ready(d, &o, k));
            if !later.is_empty() {
                eprintln!(
                    "{later:?} wait for their access to start; run the quarter again tomorrow"
                );
            }
            o.only = Some(now);
            eprintln!("loading the quarter for {:?}", o.only);
            add_records(d, &mut o);
            setup_money(d, &mut o);
            let mut rng = Rng::new(SEED);
            run_quarter(d, &mut o, &mut rng, &origin, LAST_DAY);
            if !not_loaded_yet(d, &o).contains(&"bluebonnet") {
                work_today(d, &mut o);
            }
            // What versions 3 and 4 add, for every company staging has (#571).
            catchup::catch_up(d, &mut o, &mut Books::default(), &origin);
        }
    }
    o
}

fn root(d: &dyn Driver) -> u64 {
    let nodes: Vec<NodeView> = ok("list_nodes", read(d, RUNNER, "list_nodes", ()));
    nodes
        .iter()
        .find(|n| n.parent_id.is_none())
        .expect("organization root")
        .id
}

/// The companies and places the setup stage made, found by name.
pub fn find_places(d: &dyn Driver, o: &mut Outcome) {
    let nodes: Vec<NodeView> = ok("list_nodes", read(d, RUNNER, "list_nodes", ()));
    o.root = nodes
        .iter()
        .find(|n| n.parent_id.is_none())
        .expect("organization root")
        .id;
    for c in COMPANIES {
        let company = nodes
            .iter()
            .find(|n| n.name == c.name && !n.archived && n.entity.is_some())
            .unwrap_or_else(|| panic!("{} is not there; run the setup stage first", c.name));
        o.companies.insert(c.key, company.id);
        for p in c.places {
            let place = nodes
                .iter()
                .find(|n| n.name == p.name && n.legal_entity_id == Some(company.id) && !n.archived)
                .unwrap_or_else(|| panic!("{} is not there", p.name));
            o.places.insert(p.key, place.id);
        }
    }
}

/// Everyone on staging, with the second accountant who stands in for the owner.
pub fn live_people() -> Vec<&'static Person> {
    PEOPLE
        .iter()
        .chain(std::iter::once(&LIVE_SECOND_ACCOUNTANT))
        .collect()
}

/// Staging: prints each scenario person's grants and the access changes in
/// the audit log since `ACCESS_REPORT_FROM`, so a lost grant shows who ended
/// it (#676: the finance controller's access went missing on 17 December).
/// Read-only.
fn access_report(d: &dyn Driver, grants: &[GrantView]) {
    use organization::search_api::{AuditPageView, AuditSearch};
    const ACCESS_REPORT_FROM: &str = "2026-12-16";
    if d.moves_clock() {
        return;
    }
    let mut names: BTreeMap<String, &str> = BTreeMap::new();
    for p in live_people() {
        names.insert(d.principal(p.slug).to_text(), p.slug);
        let mine: Vec<String> = grants
            .iter()
            .filter(|g| g.principal == d.principal(p.slug))
            .map(|g| {
                format!(
                    "grant:{} {:?} at {} from {} to {:?}",
                    g.id, g.role, g.node_id, g.valid_from_ns, g.valid_to_ns
                )
            })
            .collect();
        eprintln!("access: {} ({}): {:?}", p.slug, d.principal(p.slug), mine);
    }
    for action in [
        "access.",
        "role.",
        "owner",
        "handover",
        "signin_move",
        "person.",
    ] {
        let page: ApiResult<AuditPageView> = read(
            d,
            RUNNER,
            "audit_search",
            (AuditSearch {
                node_id: None,
                actor: None,
                action: Some(action.into()),
                record: None,
                from_ns: Some(at(ACCESS_REPORT_FROM, 0, 0)),
                to_ns: None,
                denied_only: false,
                before_id: None,
                limit: 200,
            },),
        );
        match page {
            Ok(p) => {
                // The repo's logs are public: only scenario people are named;
                // anyone else (the owner, a real tester) shows as "a real person",
                // and a record that names nobody from the scenario is left out.
                for r in p.rows.iter().filter(|r| !r.denied) {
                    let record = r.record.clone().unwrap_or_default();
                    let about: Vec<&str> = names
                        .iter()
                        .filter(|(id, _)| record.contains(id.as_str()))
                        .map(|(_, slug)| *slug)
                        .collect();
                    let by = names.get(&r.actor).copied();
                    // "grant:N" and "role:key" name no one, so those rows always print.
                    let plain = record.starts_with("grant:") || record.starts_with("role:");
                    if by.is_none() && about.is_empty() && !plain {
                        continue;
                    }
                    eprintln!(
                        "audit: {} {} by {} about {:?} at node {:?} {}",
                        r.at_ns,
                        r.action,
                        by.unwrap_or("a real person"),
                        about,
                        r.node_id,
                        if record.starts_with("grant:") {
                            &record
                        } else {
                            ""
                        }
                    );
                }
            }
            Err(e) => eprintln!("audit {action}: {e:?}"),
        }
    }
}

/// Staging: puts back any default permission a built-in role the scenario
/// uses has lost (#676: the Finance controller role lost `sales.read` on 17
/// December, so the finance controller couldn't read sales; the owner said to
/// go ahead on 18 December). Only missing defaults are given back; anything
/// the owner added stays. Prints what it changes.
fn restore_roles(d: &dyn Driver) {
    use organization::roles_api::{
        RoleChangeView, RoleRefArg, RolesPage, SetRolePermissionRequest,
    };
    if d.moves_clock() {
        return;
    }
    let used: Vec<RoleKey> = live_people().iter().map(|p| p.role).collect();
    let page: RolesPage = ok("roles", read(d, RUNNER, "list_roles", ()));
    for r in page.roles.iter().filter(|r| !r.fixed) {
        let RoleRefArg::BuiltIn(key) = &r.role else {
            continue;
        };
        if !used.contains(key) {
            continue;
        }
        let missing: Vec<&String> = r
            .defaults
            .iter()
            .filter(|k| !r.permissions.contains(k))
            .collect();
        let extra: Vec<&String> = r
            .permissions
            .iter()
            .filter(|k| !r.defaults.contains(k))
            .collect();
        eprintln!("role {}: missing {missing:?}, added {extra:?}", r.name);
        for k in missing {
            let c: ApiResult<RoleChangeView> = call(
                d,
                RUNNER,
                "set_role_permission",
                (SetRolePermissionRequest {
                    role: RoleRefArg::BuiltIn(*key),
                    permission: k.clone(),
                    allowed: true,
                },),
            );
            eprintln!("role {}: gave back {k}: {c:?}", r.name);
        }
    }
}

/// Staging: the runner invites everyone, since only the owner may ask to hire
/// managers and nobody can sign as the owner there. Staff and managers start at
/// once; HR and posting roles start 24 hours later.
fn invite_everyone(d: &dyn Driver, o: &mut Outcome, origin: &str) {
    // People who already have access (from a stopped run) are not invited again.
    let mut grants: Vec<GrantView> = Vec::new();
    for method in ["list_grants", "list_pending_grants"] {
        let list: Vec<GrantView> = ok(method, read(d, RUNNER, method, (o.root,)));
        grants.extend(list);
    }
    access_report(d, &grants);
    restore_roles(d);
    let joined: Vec<candid::Principal> = grants.iter().map(|g| g.principal).collect();
    for p in live_people().into_iter().filter(|p| p.slug != RUNNER) {
        if joined.contains(&d.principal(p.slug)) {
            // A company added in a later version: same role there too.
            for extra in p.companies {
                let company = o.companies[extra];
                if grants
                    .iter()
                    .any(|g| g.principal == d.principal(p.slug) && g.node_id == company)
                {
                    continue;
                }
                ok::<u64>(
                    &format!("admin gives {} the same role at a new company", p.name),
                    call(
                        d,
                        RUNNER,
                        "grant_access",
                        (GrantRequest {
                            custom_role_id: None,
                            principal: d.principal(p.slug),
                            role: p.role,
                            node_id: company,
                            mode: mode_for(p.role),
                            valid_from_ns: None,
                            valid_to_ns: valid_to(p.role),
                        },),
                    ),
                );
            }
            o.count("people joined", 1);
            continue;
        }
        let node = match p.place {
            Some(pl) => place_id(o, pl),
            None => o.companies[p.companies[0]],
        };
        let issued: InviteIssued = ok(
            &format!("admin invites {}", p.name),
            call(
                d,
                RUNNER,
                "create_invite",
                (NewInvite {
                    email: None,
                    role: p.role,
                    node_id: node,
                    mode: mode_for(p.role),
                    grant_valid_to_ns: valid_to(p.role),
                    needs_approval: false,
                    app_origin: origin.to_string(),
                    language: None,
                },),
            ),
        );
        let joined: JoinedTeam = ok(
            &format!("{} opens their invite", p.name),
            call(
                d,
                p.slug,
                "redeem_invite",
                (issued.code.clone().expect("code"),),
            ),
        );
        if joined.waiting == Some(true) {
            ok::<JoinedTeam>(
                &format!("admin lets {} in", p.name),
                call(d, RUNNER, "let_in_invite", (issued.id,)),
            );
        }
        for extra in p.companies.iter().skip(1) {
            ok::<u64>(
                &format!("admin gives {} the same role at another company", p.name),
                call(
                    d,
                    RUNNER,
                    "grant_access",
                    (GrantRequest {
                        custom_role_id: None,
                        principal: d.principal(p.slug),
                        role: p.role,
                        node_id: o.companies[extra],
                        mode: mode_for(p.role),
                        valid_from_ns: None,
                        valid_to_ns: valid_to(p.role),
                    },),
                ),
            );
        }
        o.count("people joined", 1);
    }
}

/// Staging, once HR has started: HR adds everyone's directory record with their
/// job. Nobody links a record to their own sign-in and an Admin can't manage
/// people, so HR's own record stays unlinked there until the owner links it.
fn add_records(d: &dyn Driver, o: &mut Outcome) {
    let titles = job_titles(d);
    // People an earlier run already added keep their record.
    let have: Vec<PersonView> = ok(
        "directory",
        read(d, "linh-tran", "list_people", (None::<u64>,)),
    );
    let waiting = not_loaded_yet(d, o);
    for p in live_people() {
        if let Some(found) = have.iter().find(|x| x.display_name == p.name) {
            o.people.insert(p.slug, found.id);
            continue;
        }
        // Nothing new loads this run, or the person works at a company that
        // waits for tomorrow's: their record waits too.
        if o.only.as_ref().is_some_and(|k| k.is_empty()) {
            continue;
        }
        if let Some(pl) = p.place {
            let c = company_of_place(pl).key;
            if waiting.contains(&c) && !o.loading().any(|k| k.key == c) {
                continue;
            }
        }
        let by = "linh-tran";
        let link = (p.slug != by).then(|| d.principal(p.slug).to_text());
        let (company, location) = match p.place {
            Some(pl) => (company_of_place(pl).key, Some(place_id(o, pl))),
            // The runner works for the holding company, filed under the first.
            None => (p.companies.first().copied().unwrap_or("lotus"), None),
        };
        let pid: u64 = ok(
            &format!("{by} adds {} to the directory", p.name),
            call(
                d,
                by,
                "save_person",
                (PersonInputView {
                    id: None,
                    display_name: p.name.into(),
                    work_email: Some(format!(
                        "{}@lotuspetal.example.com",
                        p.slug.replace('-', ".")
                    )),
                    work_phone: None,
                    principal: link,
                    personal: None,
                    first_job: Some(JobInputView {
                        id: None,
                        person_id: 0,
                        company_id: o.companies[company],
                        location_id: location,
                        job_title_id: titles.get(&p.title.to_lowercase()).copied(),
                        manager_id: None,
                        start_date: "2026-08-25".into(),
                        end_date: None,
                        pay_type: PayTypeKey::Hourly,
                        remote: None,
                    }),
                },),
            ),
        );
        o.people.insert(p.slug, pid);
    }
}

/// Staging: the bookkeepers' day is today, since clock times can't be dated.
fn work_today(d: &dyn Driver, o: &mut Outcome) {
    let mut rng = Rng::new(SEED ^ 0x7);
    let company = o.companies["bluebonnet"];
    let clients: Vec<ClientView> = ok("clients", read(d, "priya-nair", "list_clients", (company,)));
    let hourly: Vec<u64> = clients
        .iter()
        .filter(|c| matches!(c.billing_method, BillingMethod::Hourly))
        .map(|c| c.id)
        .collect();
    let staff = staff_at("houston");
    for p in &staff {
        let mine: MyTimeView = ok(
            "my_time",
            read(
                d,
                p.slug,
                "my_time",
                (
                    d.now_ns() - 86_400_000_000_000,
                    d.now_ns() + 86_400_000_000_000,
                ),
            ),
        );
        let job = mine.places[0].job_id;
        ok::<u64>(
            "bookkeeper clocks in",
            call(d, p.slug, "clock_in", (job, None::<u64>)),
        );
    }
    for p in &staff {
        let client = *rng.pick(&hourly);
        ok::<()>(
            "bookkeeper clocks out with the client",
            call(
                d,
                p.slug,
                "clock_out",
                (ClockOutRequest {
                    tag: TimeTag {
                        client_id: Some(client),
                        project: Some("Monthly books".into()),
                    },
                    cash_tips_cents: 0,
                    note: None,
                    device_time_ns: None,
                },),
            ),
        );
        o.count("clock-ins", 1);
    }
}

/// Opening capital, then September to November day by day.
fn run_quarter(d: &dyn Driver, o: &mut Outcome, rng: &mut Rng, origin: &str, until: &str) {
    // ---- Opening capital, the last day of August ---------------------------
    d.clock_to(at("2026-08-31", 10, 0));
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let accounts = accounts(d, company);
        let jid: u64 = ok(
            "accountant enters the owner's opening contribution",
            call(
                d,
                "priya-nair",
                "create_journal",
                (NewJournal {
                    legal_entity_id: company,
                    entry_date: "2026-08-31".into(),
                    memo: format!("Owner contribution to open {}", c.name),
                    lines: vec![
                        line(
                            accounts["1000"],
                            o.places[c.places[0].key],
                            OPENING_CAPITAL_CENTS,
                            0,
                        ),
                        line(
                            accounts["3100"],
                            o.places[c.places[0].key],
                            0,
                            OPENING_CAPITAL_CENTS,
                        ),
                    ],
                    submit: true,
                },),
            ),
        );
        let approval: Approval = ok(
            "finance controller approves the opening contribution",
            call(
                d,
                "morgan-ellis",
                "approve_journal",
                (
                    jid,
                    OPENING_CAPITAL_CENTS,
                    "Matches the transfer from the owner".to_string(),
                ),
            ),
        );
        assert_eq!(
            approval,
            Approval::Posted,
            "within the controller's journal limit"
        );
        o.expected
            .entry(c.key)
            .or_default()
            .post("1000", "3100", OPENING_CAPITAL_CENTS as i64);
        o.count("journals", 1);
    }

    // ---- September to November, day by day ---------------------------------
    let mut books = Books::default();
    let mut date = FIRST_DAY.to_string();
    let last = END_DAY.max(until);
    while date.as_str() <= last {
        run_day(d, o, rng, &mut books, &date, origin, until);
        date = add_days(&date, 1);
    }
    d.clock_to(at(last, 23, 59));
    d.settle();
}

/// Account ids by code for a company.
pub fn accounts(d: &dyn Driver, company: u64) -> BTreeMap<String, u64> {
    let list: Vec<AccountView> = ok(
        "list_accounts",
        read(d, "priya-nair", "list_accounts", (company,)),
    );
    list.into_iter().map(|a| (a.code, a.id)).collect()
}

fn line(account: u64, unit: u64, debit: u64, credit: u64) -> JournalLine {
    JournalLine {
        account_id: account,
        unit_id: unit,
        debit_cents: debit,
        credit_cents: credit,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    }
}

// ---- setup ------------------------------------------------------------------

fn setup_business(d: &dyn Driver, o: &mut Outcome) {
    let r = RUNNER;
    // On staging a stopped setup is run again: whatever is already there by
    // name is used, not added twice, including the owner's own titles.
    let nodes: Vec<NodeView> = if d.moves_clock() {
        Vec::new()
    } else {
        ok("list_nodes", read(d, r, "list_nodes", ()))
    };
    let have = |name: &str, company: Option<u64>| {
        nodes
            .iter()
            .find(|n| {
                n.name == name
                    && !n.archived
                    && match company {
                        None => n.entity.is_some(),
                        Some(c) => n.legal_entity_id == Some(c) && n.id != c,
                    }
            })
            .map(|n| n.id)
    };
    for c in COMPANIES {
        if let Some(id) = have(c.name, None) {
            o.companies.insert(c.key, id);
            for p in c.places {
                let pid = match have(p.name, Some(id)) {
                    Some(pid) => pid,
                    None => ok(
                        "admin adds a location with its address",
                        call(
                            d,
                            r,
                            "create_unit",
                            (NewUnit {
                                legal_entity_id: id,
                                kind: NodeKindKey::Location,
                                name: p.name.into(),
                                time_zone: TZ.into(),
                                address: Some(p.address.into()),
                            },),
                        ),
                    ),
                };
                o.places.insert(p.key, pid);
            }
            continue;
        }
        let id: u64 = ok(
            "admin adds a company",
            call(
                d,
                r,
                "create_legal_entity",
                (NewLegalEntity {
                    name: c.name.into(),
                    entity_type: EntityTypeKey::Company,
                    tax_id: Some(c.tax_id.into()),
                    fiscal_year_start_month: 1,
                    basis: BasisKey::Accrual,
                    time_zone: TZ.into(),
                },),
            ),
        );
        o.companies.insert(c.key, id);
        for p in c.places {
            let pid: u64 = ok(
                "admin adds a location with its address",
                call(
                    d,
                    r,
                    "create_unit",
                    (NewUnit {
                        legal_entity_id: id,
                        kind: NodeKindKey::Location,
                        name: p.name.into(),
                        time_zone: TZ.into(),
                        address: Some(p.address.into()),
                    },),
                ),
            );
            o.places.insert(p.key, pid);
        }
    }
    o.count("companies", COMPANIES.len() as u64);
    o.count("locations", o.places.len() as u64);
    // Each place's pin on the locations map, where its address is.
    for c in COMPANIES {
        for p in c.places {
            ok::<()>(
                "admin places the location's pin on the map",
                call(
                    d,
                    r,
                    "set_map_pin",
                    (o.places[p.key], p.pin.0, p.pin.1, false),
                ),
            );
        }
    }
    o.count("map pins", o.places.len() as u64);
    let catalogs: Option<CatalogsView> =
        (!d.moves_clock()).then(|| ok("catalogs", read(d, r, "list_catalogs", ())));
    for (name, min, max, billable, rate) in TITLES {
        if catalogs.as_ref().is_some_and(|c| {
            c.job_titles
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(name) && !t.archived)
        }) {
            continue;
        }
        let role = PEOPLE
            .iter()
            .find(|p| p.title == *name)
            .map_or(RoleKey::Staff, |p| p.role);
        // Admin is given one person at a time, never by a title's default.
        let role = if role == RoleKey::Admin {
            RoleKey::Staff
        } else {
            role
        };
        ok::<u64>(
            "admin adds a job title",
            call(
                d,
                r,
                "save_job_title",
                (JobTitleView {
                    id: None,
                    name: (*name).into(),
                    pay_type: PayTypeKey::Hourly,
                    pay_min_cents: (*max > 0).then_some(*min),
                    pay_max_cents: (*max > 0).then_some(*max),
                    billable: *billable,
                    bill_rate_cents: *rate,
                    cost_rate_cents: None,
                    default_role: role,
                    archived: false,
                },),
            ),
        );
    }
    let mut seen = Vec::new();
    for c in COMPANIES {
        for l in c.lines {
            if seen.contains(l) {
                continue;
            }
            seen.push(*l);
            if catalogs.as_ref().is_some_and(|c| {
                c.business_lines
                    .iter()
                    .any(|b| b.name.eq_ignore_ascii_case(l) && !b.archived)
            }) {
                continue;
            }
            ok::<u64>(
                "admin adds a business line",
                call(
                    d,
                    r,
                    "save_business_line",
                    (BusinessLineView {
                        id: None,
                        name: (*l).into(),
                        started_on: Some("2026-09-01".into()),
                        manager: None,
                        planned: false,
                        target_margin_bp: Some(1_800),
                        growth_bp: None,
                        plan_margin_bp: None,
                        archived: false,
                    },),
                ),
            );
        }
    }
}

fn hire_everyone(d: &dyn Driver, o: &mut Outcome, origin: &str, today: &str) {
    let titles = job_titles(d);
    // Leadership first (hired by the admin), then managers (hired by HR),
    // then staff (asked for by their manager, approved by HR).
    let waves: [(&[RoleKey], &str); 3] = [
        (
            &[
                RoleKey::HrManager,
                RoleKey::FinanceController,
                RoleKey::Accountant,
                RoleKey::Cpa,
            ],
            RUNNER,
        ),
        (&[RoleKey::LocationManager], "linh-tran"),
        (&[RoleKey::Staff], ""),
    ];
    let mut clock_day = today.to_string();
    let mut invited: Vec<&Person> = vec![person(RUNNER)];
    for (roles, approver) in waves {
        if approver == "linh-tran" {
            // HR has started: records for the admin and the invited leadership.
            for p in std::mem::take(&mut invited) {
                let company = p.companies.first().copied().unwrap_or("lotus");
                // Nobody links a record to their own sign-in, so the owner adds HR's.
                let by = if p.slug == "linh-tran" {
                    OWNER
                } else {
                    "linh-tran"
                };
                let pid: u64 = ok(
                    &format!("{by} adds {} to the directory", p.name),
                    call(
                        d,
                        by,
                        "save_person",
                        (PersonInputView {
                            id: None,
                            display_name: p.name.into(),
                            work_email: Some(format!(
                                "{}@lotuspetal.example.com",
                                p.slug.replace('-', ".")
                            )),
                            work_phone: None,
                            principal: Some(d.principal(p.slug).to_text()),
                            personal: None,
                            first_job: Some(JobInputView {
                                id: None,
                                person_id: 0,
                                company_id: o.companies[company],
                                location_id: None,
                                job_title_id: titles.get(&p.title.to_lowercase()).copied(),
                                manager_id: None,
                                start_date: "2026-08-25".into(),
                                end_date: None,
                                pay_type: PayTypeKey::Hourly,
                                remote: None,
                            }),
                        },),
                    ),
                );
                o.people.insert(p.slug, pid);
            }
        }
        let start = add_days(&clock_day, 1);
        for p in PEOPLE.iter().filter(|p| roles.contains(&p.role)) {
            let (company_key, place) = match p.place {
                Some(pl) => (company_of_place(pl).key, Some(place_id(o, pl))),
                None => (p.companies[0], None),
            };
            // Staff are asked for by their manager; the owner asks for the
            // managers. HR approves both (never their own request).
            let requester = match approver {
                "" => manager_of(p.place.unwrap()),
                "linh-tran" => OWNER,
                other => other,
            };
            let approver = if approver.is_empty() {
                "linh-tran"
            } else {
                approver
            };
            if approver == RUNNER {
                // Leadership: the admin invites them; HR adds their records once HR has started.
                let issued: InviteIssued = ok(
                    &format!("admin invites {}", p.name),
                    call(
                        d,
                        RUNNER,
                        "create_invite",
                        (NewInvite {
                            email: None,
                            role: p.role,
                            node_id: o.companies[company_key],
                            mode: mode_for(p.role),
                            grant_valid_to_ns: valid_to(p.role),
                            needs_approval: false,
                            app_origin: origin.to_string(),
                            language: None,
                        },),
                    ),
                );
                let joined: JoinedTeam = ok(
                    &format!("{} opens their invite", p.name),
                    call(
                        d,
                        p.slug,
                        "redeem_invite",
                        (issued.code.clone().expect("code"),),
                    ),
                );
                if joined.waiting == Some(true) {
                    ok::<JoinedTeam>(
                        &format!("admin lets {} in", p.name),
                        call(d, RUNNER, "let_in_invite", (issued.id,)),
                    );
                }
                invited.push(p);
            } else {
                let hire: u64 = ok(
                    &format!("{requester} asks to hire {}", p.name),
                    call(
                        d,
                        requester,
                        "request_hire",
                        (HireRequestInput {
                            company_id: o.companies[company_key],
                            location_id: place,
                            person_id: None,
                            display_name: p.name.into(),
                            email: None,
                            job_title_id: titles.get(&p.title.to_lowercase()).copied(),
                            role: p.role,
                            pay_type: PayTypeKey::Hourly,
                            pay_cents: p.pay_cents,
                            start_date: start.clone(),
                        },),
                    ),
                );
                let approved: HireApproved = ok(
                    &format!("{approver} approves hiring {}", p.name),
                    call(d, approver, "approve_hire", (hire, origin.to_string())),
                );
                let code = approved
                    .invite
                    .code
                    .clone()
                    .expect("a link invite has a code");
                let joined: JoinedTeam = ok(
                    &format!("{} opens their invite", p.name),
                    call(d, p.slug, "redeem_invite", (code,)),
                );
                if joined.waiting == Some(true) {
                    // HR may approve the hire but not give access: the admin lets
                    // managers in, and each manager lets their own staff in.
                    let gate = match p.role {
                        RoleKey::Staff => manager_of(p.place.unwrap()),
                        _ => RUNNER,
                    };
                    ok::<JoinedTeam>(
                        &format!("{gate} lets {} in", p.name),
                        call(d, gate, "let_in_invite", (approved.invite.id,)),
                    );
                }
                o.people.insert(p.slug, approved.person_id);
            }
            o.count("people joined", 1);
            // The same role at the other companies (one role, several places).
            for extra in p.companies.iter().skip(1) {
                ok::<u64>(
                    &format!("admin gives {} the same role at another company", p.name),
                    call(
                        d,
                        RUNNER,
                        "grant_access",
                        (GrantRequest {
                            custom_role_id: None,
                            principal: d.principal(p.slug),
                            role: p.role,
                            node_id: o.companies[extra],
                            mode: mode_for(p.role),
                            valid_from_ns: None,
                            valid_to_ns: valid_to(p.role),
                        },),
                    ),
                );
            }
        }
        // Access starts at local midnight on the start date; posting and HR
        // roles given by anyone but the owner wait 24 hours.
        clock_day = add_days(&start, 1);
        d.clock_to(at(&clock_day, 9, 0));
    }
}

/// The outside CPA's access ends after tax season.
fn valid_to(role: RoleKey) -> Option<u64> {
    (role == RoleKey::Cpa).then(|| at("2027-04-30", 0, 0))
}

fn mode_for(role: RoleKey) -> AccessMode {
    match role {
        RoleKey::FinanceController | RoleKey::Cpa => AccessMode::Oversee,
        _ => AccessMode::Operate,
    }
}

/// Active job title ids by lowercased name (names are unique ignoring case),
/// read through the people directory's title list.
fn job_titles(d: &dyn Driver) -> BTreeMap<String, u64> {
    let cat: CatalogsView = ok("catalogs", read(d, RUNNER, "list_catalogs", ()));
    cat.job_titles
        .into_iter()
        .filter(|t| !t.archived)
        .filter_map(|t| t.id.map(|id| (t.name.to_lowercase(), id)))
        .collect()
}

/// Vendors, clients, bank accounts, point-of-sale files.
fn setup_money(d: &dyn Driver, o: &mut Outcome) {
    let acct = "priya-nair";
    for (company, name, email, terms) in
        VENDORS.iter().filter(|v| o.loading().any(|c| c.key == v.0))
    {
        ok::<u64>(
            "accountant adds a vendor",
            call(
                d,
                acct,
                "save_vendor",
                (VendorView {
                    id: None,
                    legal_entity_id: o.companies[company],
                    name: (*name).into(),
                    email: Some((*email).into()),
                    terms_days: *terms,
                    archived: false,
                },),
            ),
        );
    }
    for c in CLIENTS
        .iter()
        .filter(|c| o.loading().any(|k| k.key == c.company))
    {
        ok::<u64>(
            "accountant adds a client",
            call(
                d,
                acct,
                "save_client",
                (ClientView {
                    id: 0,
                    legal_entity_id: o.companies[c.company],
                    name: c.name.into(),
                    email: c.email.into(),
                    billing_method: if c.hourly_cents > 0 {
                        BillingMethod::Hourly
                    } else {
                        BillingMethod::Fixed
                    },
                    hourly_rate_cents: c.hourly_cents,
                    terms_days: if c.hourly_cents > 0 { 15 } else { 30 },
                    delivery: InvoiceDelivery::Link,
                    unit_id: o.places[c.place],
                    business_line_id: None,
                    archived: false,
                },),
            ),
        );
    }
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let accounts = accounts(d, company);
        ok::<u64>(
            "accountant adds the operating bank account",
            call(
                d,
                acct,
                "save_bank_account",
                (SaveBankAccount {
                    id: None,
                    legal_entity_id: company,
                    name: "Operating checking".into(),
                    institution: "Lone Star Community Bank".into(),
                    last4: format!("{:04}", 4310 + c.tax_id[9..].parse::<u32>().unwrap()),
                    kind: BankAccountKind::Checking,
                    ledger_account_id: accounts["1000"],
                    first_unit: Some(BankUnitFrom {
                        effective_on: "2026-08-01".into(),
                        unit_id: o.places[c.places[0].key],
                    }),
                },),
            ),
        );
        // The bank's monthly fee is filed by a rule as it arrives; someone
        // other than its author approves it so it also files imported lines.
        let rule: u64 = ok(
            "accountant adds a rule for the bank's monthly fee",
            call(
                d,
                acct,
                "save_bank_rule",
                (organization::money_in::BankRuleView {
                    id: None,
                    account_id: accounts["6700"],
                    direction: organization::money_in::BankRuleDirection::Out,
                    bank_account_id: None,
                    legal_entity_id: company,
                    lines_matched: 0,
                    contains: BANK_FEE_TEXT.into(),
                    approved: None,
                    for_difference: None,
                    unit_id: None,
                    archived: false,
                },),
            ),
        );
        let second = if d.moves_clock() {
            OWNER
        } else {
            LIVE_SECOND_ACCOUNTANT.slug
        };
        ok::<()>(
            "a second person approves the bank rule",
            call(d, second, "approve_bank_rule", (rule,)),
        );
        if c.sells != Sells::Services {
            for p in c.places {
                ok::<()>(
                    "admin sets the location's point of sale to file uploads",
                    call(
                        d,
                        RUNNER,
                        "save_pos_connection",
                        (SavePosConnection {
                            unit_id: o.places[p.key],
                            provider: PosProvider::File,
                            square_location_id: None,
                            default_business_line_id: None,
                        },),
                    ),
                );
            }
        }
    }
    shop::add_drawers(d, o);
    shop::hand_out_items(d, o);
    shop::sign_documents(d, o);
}

// ---- the daily round ----------------------------------------------------------

/// Open items the scenario pays later and the bank lines it will import.
struct Books {
    /// Lines the bank statements will show.
    bank: Vec<BankLine>,
    /// Claims waiting for the manager: (claim id, manager, company, account, cents).
    claims_waiting: Vec<(u64, &'static str, &'static str, &'static str, i64)>,
    /// The day's clock-ins and outs at the shops, by time (#535).
    punches: Vec<(u64, shop::Punch)>,
    /// Each person's job at a place, once looked up.
    jobs: BTreeMap<(&'static str, &'static str), u64>,
    /// Drawer closes more than $10 off, for the owner in the morning.
    closes_to_review: Vec<u64>,
    /// Version 3's own random stream: shifts, punches and drawer counts.
    shift_rng: Rng,
}

impl Default for Books {
    fn default() -> Self {
        Self {
            bank: Vec::new(),
            claims_waiting: Vec::new(),
            punches: Vec::new(),
            jobs: BTreeMap::new(),
            closes_to_review: Vec::new(),
            shift_rng: Rng::new(SEED ^ 0x0555),
        }
    }
}

/// A line a bank statement will show: what it pays and how the bank words it.
#[derive(Clone, Debug)]
struct BankLine {
    company: &'static str,
    date: String,
    cents: i64,
    pay: Pay,
    /// The counterparty as banks print it, before the line's reference.
    what: String,
}

#[derive(Clone, Debug)]
enum Pay {
    Bill(u64),
    Invoice(u64),
    Deposit {
        unit: u64,
        day: String,
    },
    /// A drawer's deposit bag (#92).
    Bag(u64),
    /// The bank's monthly fee, filed by a rule as it arrives.
    Fee,
}

/// The monthly account fee each bank charges on the last day of the month.
const BANK_FEE_CENTS: i64 = 1_500;
const BANK_FEE_TEXT: &str = "MONTHLY MAINTENANCE FEE";

/// A bank's description of a vendor or client name: capitals, cut to 22.
fn bank_name(name: &str) -> String {
    let up: String = name
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect();
    up.chars()
        .take(22)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn run_day(
    d: &dyn Driver,
    o: &mut Outcome,
    rng: &mut Rng,
    b: &mut Books,
    date: &str,
    origin: &str,
    until: &str,
) {
    let dow = day_of_week(date);
    let dom: u32 = date[8..10].parse().unwrap();
    let active = date <= until;

    // Clock times can't be dated on the network: no past clock-ins there, so no
    // timesheets or invoices from hours either (see `work_today`). The same goes
    // for shop shifts and drawer counts.
    let live = !d.moves_clock();
    if !live {
        shop::queue_punches(o, b, date, until);
    }
    // Every move of the clock goes through the day's clock-ins and outs.
    let step = |o: &mut Outcome, b: &mut Books, h: u64, m: u64| {
        shop::step_to(d, o, b, at(date, h, m));
    };
    // 8:00 Monday: last week's timesheets are submitted and approved.
    if dow == 0 && date > FIRST_DAY && !live {
        step(o, b, 8, 0);
        timesheets(d, o, &add_days(date, -7));
    }
    // 8:15: the owner reviews yesterday's drawers that were more than $10 off.
    if !b.closes_to_review.is_empty() {
        step(o, b, 8, 15);
        shop::review_closes(d, o, b);
    }
    // 8:30: managers approve yesterday's expense claims.
    if !b.claims_waiting.is_empty() {
        step(o, b, 8, 30);
        for (claim, manager, company, code, cents) in std::mem::take(&mut b.claims_waiting) {
            let v: ClaimView = ok(
                "manager approves an expense claim",
                call(d, manager, "approve_claim", (claim,)),
            );
            assert!(
                matches!(v.status, ClaimStatus::Approved),
                "claim {claim}: {:?}",
                v.status
            );
            // The reimbursement posts on the day it is approved (on the
            // network, the day of the run).
            if date <= LAST_DAY && !live {
                o.expected
                    .entry(company)
                    .or_default()
                    .post(code, "2010", cents);
            }
            o.count("claims approved", 1);
        }
    }
    // 9:00 the 1st: rent bills. 9:00 Mondays: supply orders. The 10th: power.
    step(o, b, 9, 0);
    if active {
        bills_for_day(d, o, rng, b, date, dow, dom);
    }
    // 9:15 the 2nd: client invoices for last month's hours; the 15th, wholesale.
    if active || dom <= 2 {
        step(o, b, 9, 15);
        invoices_for_day(d, o, rng, b, date, dom, origin);
    }
    // 9:20 Friday: shop managers plan and publish next week.
    let next_monday = add_days(date, 3);
    if dow == 4 && !live && next_monday.as_str() >= SHIFTS_FROM && next_monday.as_str() <= until {
        step(o, b, 9, 20);
        shop::plan_week(d, o, &next_monday, until);
    }
    // 9:25: HR moves a technician to another salon from a later Monday.
    if date == MOVE.asked_on && !live {
        step(o, b, 9, 25);
        shop::move_technician(d, o);
    }
    // 9:30 to 17:00 weekdays: the bookkeepers' day.
    if active && dow < 5 && !live {
        bookkeeping_day(d, o, rng, b, date);
    }
    // 17:30 the 3rd: last month's bank statement is imported and matched.
    // 17:45 the 5th: last month is closed.
    if dom == 3 && date > "2026-09-30" {
        step(o, b, 17, 30);
        if live {
            // Card deposits match posted sales days: wait for the timer.
            wait_for_sales_days(d, b, &add_days(date, -3));
        }
        bank_month(d, o, b, &add_days(date, -3));
    }
    if dom == 5 && date > "2026-09-30" {
        step(o, b, 17, 45);
        close_month(d, o, period_of(&add_days(date, -5)));
    }
    // 18:00 the run's last day: next year's budgets, a what-if and the review cycle. The owner
    // decides them, so not on the network.
    if date == END_DAY && !live {
        step(o, b, 18, 0);
        shop::plan_next_year(d, o);
        shop::save_what_if(d, o);
        shop::start_reviews(d, o);
        extras::fill(d, o, b);
        upkeep::fill(d, o);
    }
    // 18:00: someone at a shop claims a small purchase now and then.
    if active {
        step(o, b, 18, 5);
        claims_for_day(d, o, rng, b, date);
    }
    // 21:30: each counter uploads its point-of-sale file for the day and counts
    // the drawer; the bars do the same after last call.
    if active {
        step(o, b, 21, 30);
        sales_for_day(d, o, rng, b, date, false);
        step(o, b, 23, 45);
        sales_for_day(d, o, rng, b, date, true);
    }
    step(o, b, 23, 58);
}

fn bills_for_day(
    d: &dyn Driver,
    o: &mut Outcome,
    rng: &mut Rng,
    b: &mut Books,
    date: &str,
    dow: i64,
    dom: u32,
) {
    let enter = |o: &mut Outcome,
                 b: &mut Books,
                 company: &'static str,
                 place: &str,
                 vendor: &str,
                 vref: String,
                 code: &'static str,
                 cents: u64,
                 pay_after: i64| {
        let company_id = o.companies[company];
        let accounts = accounts(d, company_id);
        let vendors: Vec<VendorView> = ok(
            "vendors",
            read(d, "priya-nair", "list_vendors", (company_id,)),
        );
        let vendor_id = vendors
            .iter()
            .find(|v| v.name == vendor)
            .and_then(|v| v.id)
            .expect("vendor");
        let bill: BillView = ok(
            "accountant enters a vendor bill",
            call(
                d,
                "priya-nair",
                "create_bill",
                (BillInputView {
                    legal_entity_id: company_id,
                    vendor_id,
                    kind: BillKind::Bill,
                    vendor_ref: Some(vref),
                    bill_date: date.into(),
                    due_date: None,
                    unit_id: o.places[place],
                    memo: None,
                    file_id: None,
                    lines: vec![BillLineView {
                        account_id: accounts[code],
                        amount_cents: cents,
                        memo: None,
                    }],
                },),
            ),
        );
        ok::<()>(
            "accountant submits the bill",
            call(d, "priya-nair", "submit_bill", (bill.id,)),
        );
        ok::<u64>(
            "finance controller approves the bill",
            call(d, "morgan-ellis", "approve_bill", (bill.id,)),
        );
        let e = o.expected.entry(company).or_default();
        e.post(code, "2000", cents as i64);
        b.bank.push(BankLine {
            company,
            date: add_days(date, pay_after),
            cents: -(cents as i64),
            pay: Pay::Bill(bill.id),
            what: format!("{} DES:ACH PMT", bank_name(vendor)),
        });
        o.count("bills", 1);
    };
    for c in o.loading().collect::<Vec<_>>() {
        for p in c.places {
            if dom == 1 {
                let landlord = if c.sells == Sells::Services {
                    "Gulf Coast Office Suites"
                } else {
                    "Prairie Commercial Properties"
                };
                enter(
                    o,
                    b,
                    c.key,
                    p.key,
                    landlord,
                    format!("RENT-{}-{}", p.key.to_uppercase(), &date[0..7]),
                    "6100",
                    p.rent_cents,
                    0,
                );
            }
            if dom == 10 && c.sells != Sells::Services {
                let cents = rng.range(38_000, 96_000);
                enter(
                    o,
                    b,
                    c.key,
                    p.key,
                    "North Texas Power & Light",
                    format!("NTPL-{}-{}", &date[0..7], p.key),
                    "6110",
                    cents,
                    18,
                );
            }
            if dow == 0 {
                match c.sells {
                    Sells::Salon => {
                        let cents = rng.range(42_000, 118_000);
                        enter(
                            o,
                            b,
                            c.key,
                            p.key,
                            "Glossworks Salon Supply",
                            format!("GW-{}-{}", date, p.key),
                            "6200",
                            cents,
                            14,
                        );
                    }
                    Sells::Bakery => {
                        let flour = rng.range(65_000, 140_000);
                        enter(
                            o,
                            b,
                            c.key,
                            p.key,
                            "Lone Star Mills",
                            format!("LSM-{}-{}", date, p.key),
                            "5100",
                            flour,
                            14,
                        );
                        let dairy = rng.range(28_000, 61_000);
                        enter(
                            o,
                            b,
                            c.key,
                            p.key,
                            "Hill Country Dairy",
                            format!("HCD-{}-{}", date, p.key),
                            "5100",
                            dairy,
                            14,
                        );
                    }
                    Sells::Bar => {
                        let cents = rng.range(180_000, 360_000);
                        enter(
                            o,
                            b,
                            c.key,
                            p.key,
                            "Trinity Beverage Distributors",
                            format!("TBD-{}-{}", date, p.key),
                            "5100",
                            cents,
                            14,
                        );
                    }
                    Sells::Services => {}
                }
            }
            if dom == 15 && c.sells == Sells::Services {
                enter(
                    o,
                    b,
                    c.key,
                    p.key,
                    "LedgerCloud Software",
                    format!("LC-{}", &date[0..7]),
                    "6510",
                    34_900,
                    25,
                );
            }
        }
    }
}

fn invoices_for_day(
    d: &dyn Driver,
    o: &mut Outcome,
    rng: &mut Rng,
    b: &mut Books,
    date: &str,
    dom: u32,
    origin: &str,
) {
    let acct = "priya-nair";
    let send =
        |o: &mut Outcome, b: &mut Books, rng: &mut Rng, company: &'static str, draft: u64| {
            d.clock_to(at(date, 9, 15));
            let sent: SentInvoice = ok(
                "accountant sends an invoice",
                call(
                    d,
                    acct,
                    "send_invoice",
                    (SendInvoiceRequest {
                        invoice_id: draft,
                        issue_date: date.into(),
                        app_origin: origin.into(),
                    },),
                ),
            );
            let inv: InvoiceView = ok("get_invoice", read(d, acct, "get_invoice", (draft,)));
            let total = inv.total_cents as i64;
            // December's invoices (for November's hours) fall after the checked months.
            if date <= LAST_DAY {
                o.expected
                    .entry(company)
                    .or_default()
                    .post("1100", "4000", total);
            }
            let _ = sent;
            // Clients pay 12 to 20 days later.
            let after = rng.range(12, 20) as i64;
            b.bank.push(BankLine {
                company,
                date: add_days(date, after),
                cents: total,
                pay: Pay::Invoice(draft),
                what: format!("{} DES:PAYMENT", bank_name(&inv.client_name)),
            });
            o.count("invoices", 1);
        };
    if dom == 2 && date > "2026-09-30" && d.moves_clock() {
        let first = format!("{}-01", &add_days(date, -2)[0..7]);
        let last = add_days(date, -2);
        let hourly: Vec<&Client> = CLIENTS
            .iter()
            .filter(|c| c.hourly_cents > 0 && o.loading().any(|k| k.key == c.company))
            .collect();
        for c in hourly {
            let clients: Vec<ClientView> = ok(
                "clients",
                read(d, acct, "list_clients", (o.companies[c.company],)),
            );
            let client = clients
                .iter()
                .find(|x| x.name == c.name)
                .expect("client")
                .id;
            let draft: u64 = ok(
                "accountant drafts an invoice from approved hours",
                call(
                    d,
                    acct,
                    "draft_invoice_from_time",
                    (client, first.clone(), last.clone()),
                ),
            );
            send(o, b, rng, c.company, draft);
        }
    }
    if dom == 15 && o.loading().any(|k| k.key == "crumb") {
        let c = CLIENTS.iter().find(|c| c.hourly_cents == 0).unwrap();
        let clients: Vec<ClientView> = ok(
            "clients",
            read(d, acct, "list_clients", (o.companies[c.company],)),
        );
        let client = clients
            .iter()
            .find(|x| x.name == c.name)
            .expect("client")
            .id;
        let loaves = rng.range(380, 520);
        let pastries = rng.range(600, 900);
        let draft: u64 = ok(
            "accountant drafts the wholesale invoice",
            call(
                d,
                acct,
                "create_invoice",
                (InvoiceDraft {
                    client_id: client,
                    memo: format!("Wholesale bread and pastries, {}", &date[0..7]),
                    lines: vec![
                        InvoiceLineInput {
                            description: "Country sourdough loaves".into(),
                            quantity_milli: loaves * 1_000,
                            unit_price_cents: 450,
                            account_id: None,
                        },
                        InvoiceLineInput {
                            description: "Croissants and kolaches".into(),
                            quantity_milli: pastries * 1_000,
                            unit_price_cents: 210,
                            account_id: None,
                        },
                    ],
                },),
            ),
        );
        send(o, b, rng, c.company, draft);
    }
}

/// Ethan and Sofia clock in at 9 and out at 5, with the client they worked for.
fn bookkeeping_day(d: &dyn Driver, o: &mut Outcome, rng: &mut Rng, b: &mut Books, date: &str) {
    let company = o.companies["bluebonnet"];
    let clients: Vec<ClientView> = ok("clients", read(d, "priya-nair", "list_clients", (company,)));
    let hourly: Vec<u64> = clients
        .iter()
        .filter(|c| matches!(c.billing_method, BillingMethod::Hourly))
        .map(|c| c.id)
        .collect();
    let staff = staff_at("houston");
    let start = 9 * 60 + 30 + rng.range(0, 20);
    shop::step_to(d, o, b, at(date, start / 60, start % 60));
    for p in &staff {
        let mine: MyTimeView = ok(
            "my_time",
            read(
                d,
                p.slug,
                "my_time",
                (
                    d.now_ns() - 86_400_000_000_000,
                    d.now_ns() + 86_400_000_000_000,
                ),
            ),
        );
        let job = mine.places[0].job_id;
        ok::<u64>(
            "bookkeeper clocks in",
            call(d, p.slug, "clock_in", (job, None::<u64>)),
        );
    }
    let end = 17 * 60 + rng.range(0, 30);
    shop::step_to(d, o, b, at(date, end / 60, end % 60));
    for p in &staff {
        let client = *rng.pick(&hourly);
        ok::<()>(
            "bookkeeper clocks out with the client",
            call(
                d,
                p.slug,
                "clock_out",
                (ClockOutRequest {
                    tag: TimeTag {
                        client_id: Some(client),
                        project: Some("Monthly books".into()),
                    },
                    cash_tips_cents: 0,
                    note: None,
                    device_time_ns: None,
                },),
            ),
        );
        o.count("clock-ins", 1);
    }
}

/// Monday: staff submit the week that started `week`, managers approve.
fn timesheets(d: &dyn Driver, o: &mut Outcome, week: &str) {
    for p in staff_at("houston") {
        let sheets: Vec<u64> = ok(
            "bookkeeper submits the week's timesheet",
            call(d, p.slug, "submit_timesheet", (week.to_string(),)),
        );
        for s in sheets {
            ok::<()>(
                "manager approves the timesheet",
                call(
                    d,
                    manager_of("houston"),
                    "decide_timesheet",
                    (s, true, String::new()),
                ),
            );
            o.count("timesheets approved", 1);
        }
    }
}

const CLAIM_VENDORS: &[(&str, &str)] = &[
    ("H-E-B", "6200"),
    ("Target", "6200"),
    ("Walgreens", "6200"),
    ("Office Depot", "6200"),
    ("Chick-fil-A", "6610"),
];

fn claims_for_day(d: &dyn Driver, o: &mut Outcome, rng: &mut Rng, b: &mut Books, date: &str) {
    for c in o
        .loading()
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|c| c.sells != Sells::Services)
    {
        for p in c.places {
            if !rng.chance(12) {
                continue;
            }
            // The move happens only where the clock moves (not on staging).
            let staff = if d.moves_clock() {
                staff_on(p.key, date)
            } else {
                staff_at(p.key)
            };
            let who = *rng.pick(&staff);
            let (vendor, code) = *rng.pick(CLAIM_VENDORS);
            let cents = rng.range(1_200, 7_400); // under the $75 receipt rule
            let accounts = accounts(d, o.companies[c.key]);
            let id: u64 = ok(
                "staff saves an expense claim",
                call(
                    d,
                    who.slug,
                    "save_claim",
                    (ClaimInputView {
                        id: None,
                        location_id: o.places[p.key],
                        spent_on: date.into(),
                        vendor: vendor.into(),
                        amount_cents: cents,
                        account_id: accounts[code],
                        client_id: None,
                        note: Some("Ran out during the shift".into()),
                        file_id: None,
                    },),
                ),
            );
            ok::<ClaimView>(
                "staff submits the claim",
                call(d, who.slug, "submit_claim", (id,)),
            );
            b.claims_waiting
                .push((id, manager_of(p.key), c.key, code, cents as i64));
            o.count("claims", 1);
        }
    }
}

const SALON_MENU: &[(&str, u64, u64)] = &[
    ("Classic manicure", 2_500, 3_000),
    ("Gel manicure", 4_000, 4_800),
    ("Spa pedicure", 4_500, 5_500),
    ("Full set acrylic", 5_500, 7_000),
    ("Dip powder", 4_800, 5_500),
    ("Eyebrow wax", 1_400, 1_800),
    ("Hot stone massage, 60 min", 8_500, 9_500),
];

const BAKERY_MENU: &[(&str, u64, u64)] = &[
    ("Latte", 475, 575),
    ("Drip coffee", 275, 325),
    ("Croissant", 375, 425),
    ("Kolache", 300, 350),
    ("Sourdough loaf", 800, 900),
    ("Cinnamon roll", 450, 500),
    ("Birthday cake, 8 inch", 3_800, 4_600),
];

const BAR_MENU: &[(&str, u64, u64)] = &[
    ("Draft beer, pint", 600, 800),
    ("Margarita", 1_000, 1_300),
    ("Old fashioned", 1_200, 1_400),
    ("Ranch water", 900, 1_100),
    ("Wings, ten", 1_300, 1_500),
    ("Brisket tacos", 1_400, 1_600),
    ("Queso and chips", 900, 1_100),
];

/// Days that aren't a usual day, so "against the same weekday" comparisons
/// have something to show: (day, kind of shop or any, percent of usual).
const UNUSUAL_DAYS: &[(&str, Option<Sells>, u64)] = &[
    // A stormy Tuesday across North Texas and Austin.
    ("2026-10-13", None, 60),
    // The night before Thanksgiving is the bars' busiest of the year.
    ("2026-11-25", Some(Sells::Bar), 180),
    // Thanksgiving: pies and rolls; the salons are closed (see `shop::open_on`).
    ("2026-11-26", Some(Sells::Bakery), 180),
    ("2026-11-26", Some(Sells::Bar), 60),
    // Black Friday nails.
    ("2026-11-27", Some(Sells::Salon), 130),
];

/// The day's point-of-sale files: the counters at 21:30 (`bars` false), the
/// bars after last call (`bars` true). Each drawer is counted after its file.
fn sales_for_day(
    d: &dyn Driver,
    o: &mut Outcome,
    rng: &mut Rng,
    b: &mut Books,
    date: &str,
    bars: bool,
) {
    sales_for_day_from(d, o, rng, b, date, bars, regulars::FROM, true);
}

/// [`sales_for_day`] with regulars from `regulars_from`; `drawers` false skips
/// the drawer counts (history).
#[allow(clippy::too_many_arguments)]
fn sales_for_day_from(
    d: &dyn Driver,
    o: &mut Outcome,
    rng: &mut Rng,
    b: &mut Books,
    date: &str,
    bars: bool,
    regulars_from: &str,
    drawers: bool,
) {
    let dow = day_of_week(date);
    for c in o
        .loading()
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|c| c.sells.is_shop() && (c.sells == Sells::Bar) == bars)
    {
        if !shop::open_on(c.sells, date) {
            continue;
        }
        for p in c.places {
            let (menu, base, tax_bp, tip_pct): (&[(&str, u64, u64)], u64, u64, u64) = match c.sells
            {
                Sells::Salon => (SALON_MENU, 26, 0, 18),
                Sells::Bar => (BAR_MENU, 60, 825, 20),
                _ => (BAKERY_MENU, 95, 825, 8),
            };
            // Weekends are busier; Sundays salons open short hours.
            let busy = match (dow, c.sells) {
                (4, Sells::Bar) => 160,
                (5, Sells::Bar) => 170,
                (6, Sells::Bar) => 90,
                (5, _) => 140,
                (6, Sells::Salon) => 70,
                (6, _) => 120,
                _ => 100,
            };
            let unusual = UNUSUAL_DAYS
                .iter()
                .find(|(day, kind, _)| *day == date && kind.is_none_or(|k| k == c.sells))
                .map_or(100, |(_, _, pct)| *pct);
            let count = base * busy / 100 * unusual / 100 + rng.range(0, base / 4);
            let mut cash_cents = 0i64;
            let mut rows = Vec::new();
            let (mut card, mut fees) = (0i64, 0i64);
            let mut e = Expected::default();
            for n in 0..count {
                let items = match c.sells {
                    Sells::Bakery => rng.range(1, 3),
                    Sells::Bar => rng.range(1, 4),
                    _ => 1,
                };
                let tender = if rng.chance(78) {
                    PosTender::Card
                } else {
                    PosTender::Cash
                };
                let mut net_total = 0i64;
                let mut tax_total = 0i64;
                let sale_id = format!("{}-{}-{:04}", p.key, date, n + 1);
                let mut sale_rows = Vec::new();
                for _ in 0..items {
                    let (name, lo, hi) = *rng.pick(menu);
                    let net = (rng.range(lo, hi) / 25 * 25) as i64;
                    let tax = (net * tax_bp as i64 + 5_000) / 10_000;
                    net_total += net;
                    tax_total += tax;
                    sale_rows.push((name, net, tax));
                }
                let tip = if tender == PosTender::Card && rng.chance(70) {
                    net_total * tip_pct as i64 / 100
                } else {
                    0
                };
                let gross = net_total + tax_total + tip;
                let fee = if tender == PosTender::Card {
                    gross * 26 / 1_000 + 10
                } else {
                    0
                };
                for (i, (name, net, tax)) in sale_rows.into_iter().enumerate() {
                    rows.push(PosFileRow {
                        sale_id: sale_id.clone(),
                        day: date.into(),
                        item: name.into(),
                        net_cents: net,
                        tax_cents: tax,
                        tip_cents: if i == 0 { tip } else { 0 },
                        tender,
                        fee_cents: if i == 0 { fee } else { 0 },
                        refund_cents: 0,
                        customer_ref: None,
                        customer_name: None,
                        customer_email: None,
                        customer_phone: None,
                    });
                }
                e.post(
                    if tender == PosTender::Card {
                        "1090"
                    } else {
                        "1050"
                    },
                    "4000",
                    net_total,
                );
                e.post(
                    if tender == PosTender::Card {
                        "1090"
                    } else {
                        "1050"
                    },
                    "2200",
                    tax_total,
                );
                e.post("1090", "2310", tip);
                e.post("5200", "1090", fee);
                if tender == PosTender::Card {
                    card += gross;
                    fees += fee;
                } else {
                    cash_cents += gross;
                }
            }
            // Version 10 (#676): the regulars who came in today are on the file.
            if matches!(c.sells, Sells::Salon | Sells::Bakery) {
                let pool = regulars::pool(p.key);
                let came = regulars::visitors(&pool, date, regulars_from);
                let named = came.len().min(count as usize);
                for (n, who) in came.into_iter().take(named).enumerate() {
                    let sale = format!("{}-{}-{:04}", p.key, date, n + 1);
                    regulars::name_on(&mut rows, &sale, who);
                }
                o.count("customer visits", named as u64);
            }
            let into = o.expected.entry(c.key).or_default();
            for (code, v) in e.by_code {
                *into.by_code.entry(code).or_default() += v;
            }
            let result: PosFileResult = ok(
                "manager uploads the day's point-of-sale file",
                call(
                    d,
                    manager_of(p.key),
                    "import_pos_file",
                    (o.places[p.key], rows),
                ),
            );
            assert_eq!(result.sales_new as u64, count, "{} on {date}", p.name);
            o.count("sales", count);
            // The card processor deposits the day's card sales less fees in 2 days.
            if card > 0 {
                b.bank.push(BankLine {
                    company: c.key,
                    date: add_days(date, 2),
                    cents: card - fees,
                    pay: Pay::Deposit {
                        unit: o.places[p.key],
                        day: date.into(),
                    },
                    what: "BANKCARD MERCHANT DEP DES:SETTLEMENT".into(),
                });
            }
            // A drawer can only be closed on its day or the next morning, so
            // not on the network for past days (see `Driver::moves_clock`).
            if drawers && d.moves_clock() && cash_cents > 0 {
                d.clock_to(d.now_ns() + 5 * 60_000_000_000);
                shop::close_drawer(d, o, b, c.key, p.key, date, cash_cents);
            }
        }
    }
}

/// The 3rd: Priya uploads last month's statement for each company and the
/// owner matches each line: a file's lines need a second person (#211), and
/// with one accountant that is the owner (#435, decision 0054).
fn bank_month(d: &dyn Driver, o: &mut Outcome, b: &mut Books, last_day: &str) {
    let month = &last_day[0..7];
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let mut lines: Vec<BankLine> = b
            .bank
            .iter()
            .filter(|l| l.company == c.key && &l.date[0..7] == month)
            .cloned()
            .collect();
        // The bank's monthly fee, which the approved rule files as it arrives.
        lines.push(BankLine {
            company: c.key,
            date: last_day.to_string(),
            cents: -BANK_FEE_CENTS,
            pay: Pay::Fee,
            what: BANK_FEE_TEXT.into(),
        });
        if lines.is_empty() {
            continue;
        }
        let banks: Vec<BankAccountView> = ok(
            "bank accounts",
            read(d, "priya-nair", "list_bank_accounts", (company,)),
        );
        let bank = banks[0].id;
        let mut rows: Vec<BankImportRow> = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            rows.push(BankImportRow {
                posted_on: l.date.clone(),
                amount_cents: l.cents,
                description: format!("{} ID:{:05}", l.what, i + 1),
                provider_id: None,
                occurrence: 1,
            });
        }
        let batches: Vec<&[BankImportRow]> = rows.chunks(400).collect();
        let started: BankImportProgress = ok(
            "accountant starts the bank statement import",
            call(
                d,
                "priya-nair",
                "start_bank_import",
                (StartBankImport {
                    bank_account_id: bank,
                    file_name: format!("statement-{}-{month}.csv", c.key),
                    file_digest: file_digest(&rows),
                    total_batches: batches.len() as u32,
                },),
            ),
        );
        for (i, batch) in batches.iter().enumerate() {
            ok::<BankImportProgress>(
                "accountant sends a batch",
                call(
                    d,
                    "priya-nair",
                    "import_bank_batch",
                    (started.import_id, i as u32, batch.to_vec()),
                ),
            );
        }
        // Match each new line to what it pays, oldest first.
        let new: Vec<BankLineView> = ok(
            "bank inbox",
            read(
                d,
                "morgan-ellis",
                "list_bank_lines",
                (
                    company,
                    BankLineFilter {
                        bank_account_id: Some(bank),
                        status: Some(BankLineStatus::New),
                        before_id: None,
                        limit: 1_000,
                    },
                ),
            ),
        );
        // Nobody signs as the owner on staging: the second accountant does it there.
        let matcher = if d.moves_clock() {
            OWNER
        } else {
            LIVE_SECOND_ACCOUNTANT.slug
        };
        let e = o.expected.entry(c.key).or_default();
        let (mut matched, mut filed) = (0, 0);
        for (i, line) in lines.iter().enumerate() {
            let (cents, pay) = (&line.cents, &line.pay);
            if matches!(pay, Pay::Fee) {
                // Filed by the rule on import: never in the inbox.
                assert!(
                    !new.iter().any(|l| l.description.starts_with(BANK_FEE_TEXT)),
                    "the bank fee rule files the fee as it arrives"
                );
                e.post("6700", "1000", -cents);
                filed += 1;
                continue;
            }
            let tag = format!("ID:{:05}", i + 1);
            let l = new
                .iter()
                .find(|l| l.description.ends_with(&tag))
                .expect("imported line");
            let target = match pay {
                Pay::Bill(id) => BankMatchTarget::Bill(*id),
                Pay::Invoice(id) => BankMatchTarget::Invoice(*id),
                Pay::Deposit { unit, day } => BankMatchTarget::SalesDeposit {
                    unit_id: *unit,
                    day: day.clone(),
                },
                Pay::Bag(id) => BankMatchTarget::CashBag(*id),
                Pay::Fee => unreachable!(),
            };
            ok::<()>(
                &format!("{matcher} matches a bank line ({pay:?})"),
                call(
                    d,
                    matcher,
                    "match_bank_line",
                    (
                        l.id,
                        vec![BankMatchPart {
                            target,
                            amount_cents: cents.abs(),
                        }],
                    ),
                ),
            );
            match pay {
                Pay::Bill(_) => e.post("2000", "1000", -cents),
                Pay::Invoice(_) => e.post("1000", "1100", *cents),
                Pay::Deposit { .. } | Pay::Bag(_) => e.post("1000", "1090", *cents),
                Pay::Fee => {}
            }
            matched += 1;
        }
        o.count("bank lines matched", matched);
        o.count("bank lines filed by a rule", filed);
    }
}

/// Waits (a timer period at a time, up to two hours) until every sales day
/// whose card deposit lands in `last_day`'s month has posted.
fn wait_for_sales_days(d: &dyn Driver, b: &Books, last_day: &str) {
    let month = &last_day[0..7];
    let mut days: Vec<(u64, String)> = b
        .bank
        .iter()
        .filter(|l| &l.date[0..7] == month)
        .filter_map(|l| match &l.pay {
            Pay::Deposit { unit, day } => Some((*unit, day.clone())),
            _ => None,
        })
        .collect();
    for _ in 0..8 {
        days.retain(|(unit, day)| {
            let v: ApiResult<Vec<organization::money_in::SalesDayView>> = read(
                d,
                "morgan-ellis",
                "list_sales_days",
                (day.clone(), Some(*unit)),
            );
            !ok("sales day", v).iter().all(|s| s.journal_id.is_some())
        });
        if days.is_empty() {
            return;
        }
        d.settle();
    }
    panic!("sales days still not posted after two hours: {days:?}");
}

/// SHA-256 of the statement as a CSV file, as the browser sends it.
fn file_digest(rows: &[BankImportRow]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for r in rows {
        h.update(format!(
            "{},{},{}\n",
            r.posted_on, r.amount_cents, r.description
        ));
    }
    h.finalize().to_vec()
}

fn close_month(d: &dyn Driver, o: &mut Outcome, period: u32) {
    for c in o.loading().collect::<Vec<_>>() {
        let company = o.companies[c.key];
        let list: Vec<CloseCheckView> = ok(
            "close checklist",
            read(d, "priya-nair", "close_checklist", (company, period)),
        );
        for item in list {
            ok::<()>(
                "accountant ticks the close checklist",
                call(
                    d,
                    "priya-nair",
                    "set_close_check",
                    (SetCloseCheck {
                        legal_entity_id: company,
                        period,
                        unit_id: item.unit_id,
                        item: item.item,
                        state: Some(CloseCheckState::Done),
                        note: String::new(),
                    },),
                ),
            );
        }
        ok::<()>(
            "accountant soft-closes the month",
            call(d, "priya-nair", "soft_close_period", (company, period)),
        );
        o.count("months closed", 1);
    }
}

/// The accountant ticks the book entries the statement shows that no bank line
/// matched (#641): here, invoice payments recorded on the invoice that the sample
/// bank file leaves out. Lines from the file tick themselves.
pub fn tick_what_the_statement_shows(d: &dyn Driver, bank: u64, month: &str) {
    let w: organization::money_in::BankReconcileWorkView = ok(
        "the reconcile tick list",
        driver::read(
            d,
            "priya-nair",
            "bank_reconcile_work",
            (bank, month.to_string()),
        ),
    );
    for i in w.items.iter().filter(|i| !i.by_line && !i.ticked) {
        ok::<organization::money_in::BankReconcileWorkView>(
            "the accountant ticks an entry on the statement",
            driver::call(
                d,
                "priya-nair",
                "tick_bank_reconcile",
                (bank, month.to_string(), i.journal_id, true),
            ),
        );
    }
}
