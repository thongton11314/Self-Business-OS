//! Benchmark dataset and scenarios (issue #38, pre-production review P7).
//!
//! Builds a synthetic organization the size of year 3 (10 locations, 100 staff,
//! 3 years of journals and audit events) from a fixed seed, so instruction counts
//! are the same on every run. Generated names only: no real or personal data.
//!
//! The canister's `bench` feature (never in a release build) seeds this in steps
//! that each fit one update call, then measures every [`SCENARIOS`] entry with the
//! instruction counter. `tests/integration/tests/benchmarks.rs` checks the budgets.

use crate::access::{self, GrantInput, Mode, Role};
use crate::ledger::{self, JournalInput, LineInput};
use crate::org::{self, Basis, EntityInput, EntityType, NodeKind, UnitInput};
use crate::{CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

pub const OWNER: &str = "bench-owner";
pub const ACCOUNTANT: &str = "bench-accountant";
pub const CONTROLLER: &str = "bench-controller";

/// 2024-01-01T00:00:00Z: the dataset's first day.
const START_NS: u64 = 1_704_067_200_000_000_000;
const MONTH_NS: u64 = 30 * 24 * 3600 * 1_000_000_000;
/// "Now" for the benchmarks: just after the dataset's last month.
pub const NOW_NS: u64 = START_NS + 37 * MONTH_NS;

/// How big the dataset is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub seed: u64,
    pub companies: usize,
    pub locations_per_company: usize,
    pub staff: usize,
    pub months: u32,
    pub journals: u64,
    pub audit_events: u64,
    /// Journals per seeding step.
    pub journal_chunk: u64,
    /// Audit events per seeding step.
    pub audit_chunk: u64,
    /// Point-of-sale customers (made with the structure) and sales.
    pub customers: u64,
    pub orders: u64,
    /// Sales per seeding step.
    pub order_chunk: u64,
}

impl Plan {
    /// Year 3 of the design's target business (review P7): 10 locations, 100 staff,
    /// 300,000 journal lines (3 per journal), 2,000,000 audit events.
    pub const fn year_three(seed: u64) -> Self {
        Plan {
            seed,
            companies: 2,
            locations_per_company: 5,
            staff: 100,
            months: 36,
            journals: 100_000,
            audit_events: 2_000_000,
            journal_chunk: 2_000,
            audit_chunk: 50_000,
            customers: 8_000,
            orders: 200_000,
            order_chunk: 50_000,
        }
    }

    /// The same shape, small enough for unit tests.
    pub const fn small(seed: u64) -> Self {
        Plan {
            seed,
            companies: 2,
            locations_per_company: 2,
            staff: 6,
            months: 6,
            journals: 300,
            audit_events: 1_000,
            journal_chunk: 100,
            audit_chunk: 400,
            customers: 40,
            orders: 600,
            order_chunk: 300,
        }
    }
}

/// One seeding step; each fits in one update call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Structure,
    Journals {
        from: u64,
        to: u64,
    },
    Audit {
        from: u64,
        to: u64,
    },
    Orders {
        from: u64,
        to: u64,
    },
    /// The hourly timer's loyalty figures, as they would be on the day.
    Loyalty,
}

pub fn steps(plan: &Plan) -> Vec<Step> {
    let mut out = vec![Step::Structure];
    let mut n = 0;
    while n < plan.journals {
        let to = (n + plan.journal_chunk).min(plan.journals);
        out.push(Step::Journals { from: n, to });
        n = to;
    }
    n = 0;
    while n < plan.audit_events {
        let to = (n + plan.audit_chunk).min(plan.audit_events);
        out.push(Step::Audit { from: n, to });
        n = to;
    }
    n = 0;
    while n < plan.orders {
        let to = (n + plan.order_chunk).min(plan.orders);
        out.push(Step::Orders { from: n, to });
        n = to;
    }
    out.push(Step::Loyalty);
    out
}

/// SplitMix64: small, fast and the same everywhere.
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64, stream: u64, n: u64) -> Self {
        let mut r = Rng(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ n);
        r.next();
        r
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn owner() -> Ctx {
    Ctx {
        actor: OWNER.into(),
        now_ns: START_NS,
    }
}

fn staff_principal(i: usize) -> String {
    format!("bench-staff-{i:03}")
}

/// The ids the generator and scenarios need, read back from the database.
#[derive(Clone, Debug)]
pub struct Shape {
    pub root: i64,
    pub companies: Vec<Company>,
}

#[derive(Clone, Debug)]
pub struct Company {
    pub id: i64,
    pub locations: Vec<i64>,
    pub cash: i64,
    pub revenue: i64,
    pub sales_tax: i64,
    pub expenses: Vec<i64>,
}

pub fn shape(conn: &Connection) -> CoreResult<Shape> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("no organization".into()))?;
    let mut stmt = conn.prepare(
        "SELECT id FROM node WHERE kind = 'legal_entity' AND status = 'active' ORDER BY id",
    )?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut companies = Vec::new();
    for id in ids {
        let locations: Vec<i64> = conn
            .prepare("SELECT id FROM node WHERE parent_id = ?1 AND kind = 'location' ORDER BY id")?
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let acct = |code: &str| -> CoreResult<i64> {
            Ok(conn.query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                params![id, code],
                |r| r.get(0),
            )?)
        };
        let expenses: Vec<i64> = conn
            .prepare(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code",
            )?
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        companies.push(Company {
            id,
            locations,
            cash: acct("1000")?,
            revenue: acct("4000")?,
            sales_tax: acct("2200")?,
            expenses,
        });
    }
    Ok(Shape { root, companies })
}

/// Runs one seeding step.
pub fn seed(conn: &Connection, plan: &Plan, step: Step) -> CoreResult<()> {
    match step {
        Step::Structure => structure(conn, plan),
        Step::Journals { from, to } => journals(conn, plan, &shape(conn)?, from, to),
        Step::Audit { from, to } => audit(conn, plan, &shape(conn)?, from, to),
        Step::Orders { from, to } => orders(conn, plan, &shape(conn)?, from, to),
        Step::Loyalty => crate::loyalty::refresh(conn, NOW_NS, &mut || true).map(|_| ()),
    }
}

fn structure(conn: &Connection, plan: &Plan) -> CoreResult<()> {
    let o = owner();
    access::bootstrap_owner(
        conn,
        &Ctx::system(START_NS),
        OWNER,
        "Bench Org",
        "America/Chicago",
    )?;
    let mut locations = Vec::new();
    let mut first_company = None;
    for c in 0..plan.companies {
        let company = org::create_legal_entity(
            conn,
            &o,
            &EntityInput {
                name: format!("Company {}", c + 1),
                entity_type: EntityType::Company,
                tax_id: Some(format!("00-000000{c}")),
                fiscal_year_start_month: 1,
                basis: Basis::Accrual,
                time_zone: "America/Chicago".into(),
            },
        )?;
        first_company.get_or_insert(company);
        for l in 0..plan.locations_per_company {
            locations.push(org::create_unit(
                conn,
                &o,
                &UnitInput {
                    legal_entity_id: company,
                    kind: NodeKind::Location,
                    name: format!("Location {}-{}", c + 1, l + 1),
                    time_zone: "America/Chicago".into(),
                    address: None,
                },
            )?);
        }
    }
    let give = |who: String, role, node, mode| {
        access::grant(
            conn,
            &o,
            &GrantInput {
                custom_role_id: None,
                principal: who,
                role,
                node_id: node,
                mode,
                valid_from_ns: None,
                valid_to_ns: None,
            },
        )
    };
    let company = first_company.ok_or_else(|| CoreError::Invalid("no companies".into()))?;
    give(ACCOUNTANT.into(), Role::Accountant, company, Mode::Operate)?;
    give(
        CONTROLLER.into(),
        Role::FinanceController,
        company,
        Mode::Oversee,
    )?;
    for i in 0..plan.staff {
        let at = locations[i % locations.len()];
        give(staff_principal(i), Role::Staff, at, Mode::Operate)?;
    }
    let mut cust = conn.prepare_cached(
        "INSERT INTO customer (id, first_name, last_name, home_unit_id, created_at_ns, updated_at_ns)
         VALUES (?1, ?2, 'Bench', ?3, ?4, ?4)",
    )?;
    let mut link = conn
        .prepare_cached("INSERT INTO customer_link (customer_ref, customer_id) VALUES (?1, ?2)")?;
    for i in 1..=plan.customers as i64 {
        let home = locations[i as usize % locations.len()];
        cust.execute(params![i, format!("Customer {i}"), home, START_NS as i64])?;
        link.execute(params![format!("BC-{i}"), i])?;
    }
    Ok(())
}

/// Point-of-sale sales spread over the plan's months; four in five name a
/// customer, each of whom mostly visits their home location.
fn orders(conn: &Connection, plan: &Plan, shape: &Shape, from: u64, to: u64) -> CoreResult<()> {
    let units: Vec<i64> = shape
        .companies
        .iter()
        .flat_map(|c| c.locations.iter().copied())
        .collect();
    let days = plan.months as i64 * 30;
    let start = crate::localtime::days_from_civil(2024, 1, 1);
    let mut stmt = conn.prepare_cached(
        "INSERT INTO pos_order (unit_id, external_id, business_day, customer_ref, total_cents)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for n in from..to {
        let mut rng = Rng::new(plan.seed, 3, n);
        let day = start + (n as i64 * days / plan.orders.max(1) as i64);
        let (y, m, d) = crate::localtime::civil_from_days(day);
        let customer =
            (rng.below(5) != 0 && plan.customers > 0).then(|| 1 + rng.below(plan.customers) as i64);
        let unit = match customer {
            Some(c) if rng.below(10) != 0 => units[c as usize % units.len()],
            _ => units[rng.below(units.len() as u64) as usize],
        };
        stmt.execute(params![
            unit,
            format!("B{n}"),
            format!("{y:04}-{m:02}-{d:02}"),
            customer.map(|c| format!("BC-{c}")),
            1_000 + rng.below(20_000) as i64
        ])?;
    }
    // Each sale's ledger-ready amounts, as a Square day leaves them: sales, tax,
    // card or cash, and the card fee (#763). Orders are inserted in order, so
    // sale `n` is row `n + 1`.
    conn.execute(
        "INSERT INTO pos_entry (unit_id, external_id, bucket, for_day, business_day,
                                amount_cents, posted, created_at_ns)
         SELECT o.unit_id, o.external_id, b.column1, o.business_day, o.business_day,
                CASE b.column1
                    WHEN 'sales' THEN o.total_cents * 92 / 100
                    WHEN 'tax' THEN o.total_cents - o.total_cents * 92 / 100
                    WHEN 'fees' THEN o.total_cents * 3 / 100
                    ELSE o.total_cents END,
                1, ?3
         FROM pos_order o
         JOIN (VALUES ('sales'), ('tax'), ('card'), ('cash'), ('fees')) b
           ON b.column1 IN ('sales', 'tax')
           OR (b.column1 IN ('card', 'fees')) = (o.rowid % 3 != 0)
         WHERE o.rowid > ?1 AND o.rowid <= ?2",
        params![from as i64, to as i64, START_NS as i64],
    )?;
    Ok(())
}

fn date_of(plan: &Plan, n: u64, rng: &mut Rng) -> (String, u32, u64) {
    let month = (n * plan.months as u64 / plan.journals.max(1)) as u32;
    let year = 2024 + month / 12;
    let m = month % 12 + 1;
    let day = 1 + rng.below(28) as u32;
    let at = START_NS + month as u64 * MONTH_NS + (day as u64 - 1) * 86_400_000_000_000;
    (format!("{year}-{m:02}-{day:02}"), year * 100 + m, at)
}

/// The generated journal `n`: a sale (cash, revenue, sales tax) or an expense
/// paid from cash, at one location, already posted.
pub fn journal_input(plan: &Plan, shape: &Shape, n: u64) -> (JournalInput, u64) {
    let mut rng = Rng::new(plan.seed, 1, n);
    let c = &shape.companies[(n % shape.companies.len() as u64) as usize];
    let unit = c.locations[rng.below(c.locations.len() as u64) as usize];
    let (date, _, at) = date_of(plan, n, &mut rng);
    let amount = 100 + rng.below(500_000) as i64;
    let line = |account_id, debit_cents, credit_cents| LineInput {
        account_id,
        unit_id: unit,
        debit_cents,
        credit_cents,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    let lines = if rng.below(3) > 0 {
        let tax = amount * 8 / 100;
        vec![
            line(c.cash, amount + tax, 0),
            line(c.revenue, 0, amount),
            line(c.sales_tax, 0, tax),
        ]
    } else {
        let e1 = c.expenses[rng.below(c.expenses.len() as u64) as usize];
        let e2 = c.expenses[rng.below(c.expenses.len() as u64) as usize];
        let part = amount / 3;
        vec![
            line(e1, amount - part, 0),
            line(e2, part.max(1), 0),
            line(c.cash, 0, amount - part + part.max(1)),
        ]
    };
    (
        JournalInput {
            legal_entity_id: c.id,
            entry_date: date,
            memo: format!("Generated {n}"),
            lines,
            submit: true,
        },
        at,
    )
}

/// Inserts posted journals directly (bulk load; the rules are tested elsewhere)
/// and adds their lines to the running balances.
fn journals(conn: &Connection, plan: &Plan, shape: &Shape, from: u64, to: u64) -> CoreResult<()> {
    let mut j_stmt = conn.prepare_cached(
        "INSERT INTO journal (legal_entity_id, entry_date, period, memo, source, status,
             total_cents, created_by, created_at_ns, posted_at_ns)
         VALUES (?1, ?2, ?3, ?4, 'bench', 'submitted', ?5, ?6, ?7, ?7)",
    )?;
    let mut l_stmt = conn.prepare_cached(
        "INSERT INTO journal_line (journal_id, account_id, unit_id, debit_cents, credit_cents)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    // Lines go in while the journal is open, then it is marked posted (posted
    // journals take no new lines).
    let mut post_stmt =
        conn.prepare_cached("UPDATE journal SET status = 'posted' WHERE id = ?1")?;
    let mut b_stmt = conn.prepare_cached(
        "INSERT INTO balance (legal_entity_id, unit_id, account_id, period, debit_cents, credit_cents)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT DO UPDATE SET debit_cents = debit_cents + excluded.debit_cents,
                                   credit_cents = credit_cents + excluded.credit_cents",
    )?;
    for n in from..to {
        let (j, at) = journal_input(plan, shape, n);
        let period = ledger::period_of(&j.entry_date)?;
        let total: i64 = j.lines.iter().map(|l| l.debit_cents).sum();
        j_stmt.execute(params![
            j.legal_entity_id,
            j.entry_date,
            period,
            j.memo,
            total,
            ACCOUNTANT,
            at as i64
        ])?;
        let id = conn.last_insert_rowid();
        for l in &j.lines {
            l_stmt.execute(params![
                id,
                l.account_id,
                l.unit_id,
                l.debit_cents,
                l.credit_cents
            ])?;
            b_stmt.execute(params![
                j.legal_entity_id,
                l.unit_id,
                l.account_id,
                period,
                l.debit_cents,
                l.credit_cents
            ])?;
        }
        post_stmt.execute([id])?;
    }
    Ok(())
}

const ACTIONS: [&str; 8] = [
    "clock.in",
    "clock.out",
    "visit.record",
    "journal.create",
    "journal.approve",
    "expense.submit",
    "node.update",
    "access.grant",
];

fn audit(conn: &Connection, plan: &Plan, shape: &Shape, from: u64, to: u64) -> CoreResult<()> {
    let units: Vec<i64> = shape
        .companies
        .iter()
        .flat_map(|c| c.locations.iter().copied())
        .collect();
    let span = plan.months as u64 * MONTH_NS;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO audit_event (at_ns, actor, node_id, action, record, before_digest,
             after_digest, outcome)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for n in from..to {
        let mut rng = Rng::new(plan.seed, 2, n);
        let at = START_NS + (n as u128 * span as u128 / plan.audit_events.max(1) as u128) as u64;
        let actor = staff_principal(rng.below(plan.staff as u64) as usize);
        let unit = units[rng.below(units.len() as u64) as usize];
        let action = ACTIONS[rng.below(ACTIONS.len() as u64) as usize];
        let digest =
            |rng: &mut Rng| -> Vec<u8> { (0..4).flat_map(|_| rng.next().to_le_bytes()).collect() };
        let before = digest(&mut rng);
        let after = digest(&mut rng);
        let outcome = if rng.below(100) == 0 { "denied" } else { "ok" };
        stmt.execute(params![
            at as i64,
            actor,
            unit,
            action,
            format!("{action}:{n}"),
            before,
            after,
            outcome
        ])?;
    }
    Ok(())
}

/// Which instruction budget a scenario must stay under (review P7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Budget {
    /// Report or screen query: 1B (20% of the 5B query limit).
    Query,
    /// One write: 4B (10% of the 40B update limit).
    Write,
    /// One step of a canister timer: 20B (half the 40B message limit).
    Timer,
    /// Must go over the query budget: proves the dataset is big enough to catch a
    /// report that scans journal lines.
    Canary,
}

impl Budget {
    pub const fn instructions(self) -> u64 {
        match self {
            Budget::Query | Budget::Canary => 1_000_000_000,
            Budget::Write => 4_000_000_000,
            Budget::Timer => 20_000_000_000,
        }
    }
}

/// Every measured operation, in the order the canister runs them.
pub const SCENARIOS: &[(&str, Budget)] = &[
    ("noop", Budget::Query),
    ("trial_balance.company.year", Budget::Query),
    ("trial_balance.company.three_years", Budget::Query),
    ("trial_balance.location.three_years", Budget::Query),
    ("statement.pnl.company.year", Budget::Query),
    ("statement.pnl.company.three_years", Budget::Query),
    ("statement.pnl.location.three_years", Budget::Query),
    ("statement.pnl.organization.three_years", Budget::Query),
    ("statement.balance_sheet.organization", Budget::Query),
    ("statement.cash_flow.company.year", Budget::Query),
    ("general_ledger.account.first_page", Budget::Query),
    ("list_journals.first_page", Budget::Query),
    ("list_journals.posted.deep_page", Budget::Query),
    ("get_journal", Budget::Query),
    ("list_accounts", Budget::Query),
    ("list_nodes.owner", Budget::Query),
    ("list_grants.root", Budget::Query),
    ("authorize.staff", Budget::Query),
    ("audit.count", Budget::Query),
    ("home.owner", Budget::Query),
    ("insights.organization", Budget::Query),
    ("insights.location", Budget::Query),
    ("tasks.inbox", Budget::Query),
    ("dashboard.owner", Budget::Query),
    ("loyalty.organization", Budget::Query),
    ("loyalty.location", Budget::Query),
    ("loyalty.refresh.organization", Budget::Timer),
    ("sales_range.organization.day", Budget::Query),
    ("sales_range.organization.month", Budget::Query),
    ("create_journal", Budget::Write),
    ("approve_journal.posts", Budget::Write),
    ("grant_access", Budget::Write),
    ("canary.trial_balance_from_journal_lines", Budget::Canary),
];

fn as_actor(actor: &str) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: NOW_NS,
    }
}

/// What a scenario needs to know about the dataset. Looked up before the
/// instruction counter starts: finding the last journal alone costs ~53M
/// instructions on the year-three dataset, which earlier runs counted in every
/// scenario (the old `noop` row read ~0.1B, though a call's fixed cost is ~1 to 5M).
pub struct Prepared {
    shape: Shape,
    last_journal: Option<i64>,
}

/// Looks up what [`run`] needs, outside the measured part.
pub fn prepare(conn: &Connection) -> CoreResult<Prepared> {
    let shape = shape(conn)?;
    let last_journal: Option<i64> = conn
        .query_row(
            "SELECT MAX(id) FROM journal WHERE legal_entity_id = ?1",
            [shape.companies[0].id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(Prepared {
        shape,
        last_journal,
    })
}

/// Runs one scenario. The canister wraps this with the instruction counter.
pub fn run(conn: &Connection, plan: &Plan, prepared: &Prepared, name: &str) -> CoreResult<()> {
    let s = &prepared.shape;
    let c = &s.companies[0];
    let first_period = 202_401;
    let last_period = {
        let m = plan.months.saturating_sub(1);
        (2024 + m / 12) * 100 + m % 12 + 1
    };
    let last_year_from = (last_period / 100) * 100 + 1;
    let acct = as_actor(ACCOUNTANT);
    let last_journal = prepared.last_journal;
    let mid = last_journal.unwrap_or(1) / 2;
    match name {
        "noop" => {}
        "home.owner" => {
            crate::home::home(conn, &as_actor(OWNER))?;
        }
        "insights.organization" => {
            use crate::reports::Scope;
            crate::insights::insights(conn, &as_actor(OWNER), Scope::Organization, last_period)?;
        }
        "loyalty.organization" => {
            use crate::reports::Scope;
            crate::loyalty::measures(conn, &as_actor(OWNER), Scope::Organization)?;
        }
        "loyalty.location" => {
            use crate::reports::Scope;
            crate::loyalty::measures(conn, &as_actor(OWNER), Scope::Unit(c.locations[0]))?;
        }
        "loyalty.refresh.organization" => {
            // The timer's biggest step: the whole organization, worked out again.
            let root = s.root;
            conn.execute("DELETE FROM loyalty_metric WHERE node_id = ?1", [root])?;
            let mut once = true;
            crate::loyalty::refresh(conn, NOW_NS, &mut || std::mem::take(&mut once))?;
        }
        "insights.location" => {
            use crate::reports::Scope;
            let scope = Scope::Unit(c.locations[0]);
            crate::insights::insights(conn, &as_actor(OWNER), scope, last_period)?;
        }
        "sales_range.organization.day" | "sales_range.organization.month" => {
            // The Sales page's totals for the plan's last full month, or its
            // last day: every location, as the owner (#763).
            let p = if last_period % 100 == 1 {
                last_period - 89
            } else {
                last_period - 1
            };
            let (y, m) = (p / 100, p % 100);
            let (from, to) = if name.ends_with("day") {
                (format!("{y}-{m:02}-28"), format!("{y}-{m:02}-28"))
            } else {
                (format!("{y}-{m:02}-01"), format!("{y}-{m:02}-28"))
            };
            crate::sales::range_summaries(conn, &as_actor(OWNER), &from, &to, None)?;
        }
        "tasks.inbox" => {
            crate::tasks::inbox(conn, &as_actor(OWNER))?;
        }
        "dashboard.owner" => {
            let owner = crate::dashboards::Which::Template("owner".into());
            crate::dashboards::view(conn, &as_actor(OWNER), &owner, &Default::default())?;
        }
        "trial_balance.company.year" => {
            ledger::trial_balance(conn, &acct, c.id, None, last_year_from, last_period)?;
        }
        "trial_balance.company.three_years" => {
            ledger::trial_balance(conn, &acct, c.id, None, first_period, last_period)?;
        }
        "trial_balance.location.three_years" => {
            ledger::trial_balance(
                conn,
                &acct,
                c.id,
                Some(c.locations[0]),
                first_period,
                last_period,
            )?;
        }
        "statement.pnl.company.year"
        | "statement.pnl.company.three_years"
        | "statement.pnl.location.three_years"
        | "statement.pnl.organization.three_years"
        | "statement.balance_sheet.organization"
        | "statement.cash_flow.company.year" => {
            use crate::reports::{statement, Basis, Kind, Scope};
            let owner = as_actor(OWNER);
            let (scope, kind, from) = match name {
                "statement.pnl.company.year" => {
                    (Scope::Company(c.id), Kind::ProfitAndLoss, last_year_from)
                }
                "statement.pnl.company.three_years" => {
                    (Scope::Company(c.id), Kind::ProfitAndLoss, first_period)
                }
                "statement.pnl.location.three_years" => (
                    Scope::Unit(c.locations[0]),
                    Kind::ProfitAndLoss,
                    first_period,
                ),
                "statement.pnl.organization.three_years" => {
                    (Scope::Organization, Kind::ProfitAndLoss, first_period)
                }
                "statement.balance_sheet.organization" => {
                    (Scope::Organization, Kind::BalanceSheet, first_period)
                }
                _ => (Scope::Company(c.id), Kind::CashFlow, last_year_from),
            };
            statement(conn, &owner, scope, kind, Basis::Accrual, from, last_period)?;
        }
        "general_ledger.account.first_page" => {
            let cash: i64 = conn.query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
                [c.id],
                |r| r.get(0),
            )?;
            ledger::general_ledger(
                conn,
                &acct,
                &ledger::LedgerQuery {
                    legal_entity_id: c.id,
                    account_id: Some(cash),
                    from_period: first_period,
                    to_period: last_period,
                    limit: 200,
                    ..Default::default()
                },
            )?;
        }
        "list_journals.first_page" => {
            ledger::list_journals(conn, &acct, c.id, None, None, 50)?;
        }
        "list_journals.posted.deep_page" => {
            ledger::list_journals(
                conn,
                &acct,
                c.id,
                Some(ledger::Status::Posted),
                Some(mid),
                50,
            )?;
        }
        "get_journal" => {
            ledger::get_journal(conn, &acct, mid.max(1))?;
        }
        "list_accounts" => {
            ledger::list_accounts(conn, &acct, c.id)?;
        }
        "list_nodes.owner" => {
            org::list_nodes(conn, &as_actor(OWNER))?;
        }
        "list_grants.root" => {
            access::list_grants(conn, &as_actor(OWNER), s.root)?;
        }
        "authorize.staff" => {
            access::authorize(
                conn,
                &as_actor(&staff_principal(0)),
                access::cap::ORG_READ,
                c.locations[0],
            )?;
        }
        "audit.count" => {
            crate::audit::count(conn)?;
        }
        "create_journal" => {
            let (j, _) = journal_input(plan, s, plan.journals);
            ledger::create_journal(conn, &acct, &fix_company(j, c))?;
        }
        "approve_journal.posts" => {
            let id: i64 = conn.query_row(
                "SELECT MAX(id) FROM journal WHERE status = 'submitted' AND legal_entity_id = ?1",
                [c.id],
                |r| r.get(0),
            )?;
            ledger::approve_journal(conn, &as_actor(CONTROLLER), id, "ok")?;
        }
        "grant_access" => {
            access::grant(
                conn,
                &as_actor(OWNER),
                &GrantInput {
                    custom_role_id: None,
                    principal: "bench-new-staff".into(),
                    role: Role::Staff,
                    node_id: c.locations[0],
                    mode: Mode::Operate,
                    valid_from_ns: None,
                    valid_to_ns: None,
                },
            )?;
        }
        "canary.trial_balance_from_journal_lines" => {
            // What a report must never do: total the journal lines themselves.
            let mut stmt = conn.prepare_cached(
                "SELECT l.account_id, SUM(l.debit_cents), SUM(l.credit_cents)
                 FROM journal_line l JOIN journal j ON j.id = l.journal_id
                 WHERE j.legal_entity_id = ?1 AND j.status = 'posted'
                   AND j.period BETWEEN ?2 AND ?3
                 GROUP BY l.account_id",
            )?;
            for row in stmt.query_map(params![c.id, first_period, last_period], |r| {
                r.get::<_, i64>(0)
            })? {
                row?;
            }
        }
        other => return Err(CoreError::Invalid(format!("unknown benchmark {other}"))),
    }
    Ok(())
}

/// The generated journal may belong to either company; move it to `c`.
fn fix_company(mut j: JournalInput, c: &Company) -> JournalInput {
    let unit = c.locations[0];
    let total: i64 = j.lines.iter().map(|l| l.debit_cents).sum();
    j.legal_entity_id = c.id;
    j.lines = vec![
        LineInput {
            account_id: c.expenses[0],
            unit_id: unit,
            debit_cents: total,
            credit_cents: 0,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        },
        LineInput {
            account_id: c.cash,
            unit_id: unit,
            debit_cents: 0,
            credit_cents: total,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        },
    ];
    j
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_db, with_tx};
    use sha2::{Digest, Sha256};

    fn build(plan: &Plan) -> Connection {
        let mut conn = test_db();
        for step in steps(plan) {
            with_tx(&mut conn, |tx| seed(tx, plan, step)).unwrap();
        }
        conn
    }

    fn fingerprint(conn: &Connection) -> Vec<u8> {
        let mut h = Sha256::new();
        for sql in [
            "SELECT id, legal_entity_id, entry_date, period, total_cents FROM journal ORDER BY id",
            "SELECT id, journal_id, account_id, unit_id, debit_cents, credit_cents FROM journal_line ORDER BY id",
            "SELECT legal_entity_id, unit_id, account_id, period, debit_cents, credit_cents FROM balance ORDER BY 1,2,3,4",
            "SELECT id, at_ns, actor, node_id, action, record, hex(before_digest), outcome FROM audit_event ORDER BY id",
            "SELECT principal, role, node_id, mode FROM access_grant ORDER BY id",
        ] {
            let mut stmt = conn.prepare(sql).unwrap();
            let cols = stmt.column_count();
            let mut rows = stmt.query([]).unwrap();
            while let Some(r) = rows.next().unwrap() {
                for i in 0..cols {
                    let v: rusqlite::types::Value = r.get(i).unwrap();
                    h.update(format!("{v:?}|"));
                }
            }
        }
        h.finalize().to_vec()
    }

    #[test]
    fn the_same_seed_builds_the_same_dataset() {
        let plan = Plan::small(7);
        assert_eq!(fingerprint(&build(&plan)), fingerprint(&build(&plan)));
        assert_ne!(
            fingerprint(&build(&plan)),
            fingerprint(&build(&Plan::small(8)))
        );
    }

    #[test]
    fn the_dataset_balances_and_has_the_planned_size() {
        let plan = Plan::small(1);
        let conn = build(&plan);
        assert_eq!(ledger::imbalance_cents(&conn).unwrap(), 0);
        let lines: i64 = conn
            .query_row("SELECT COUNT(*) FROM journal_line", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lines as u64, plan.journals * 3);
        assert!(crate::audit::count(&conn).unwrap() >= plan.audit_events);
        // Every sale has its sales and tax amounts, and card or cash (#763).
        let entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM pos_entry", [], |r| r.get(0))
            .unwrap();
        assert!(entries as u64 >= plan.orders * 3);
    }

    #[test]
    fn every_scenario_runs() {
        let plan = Plan::small(1);
        let mut conn = build(&plan);
        for (name, _) in SCENARIOS {
            with_tx(&mut conn, |tx| run(tx, &plan, &prepare(tx)?, name))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn audit_times_spread_over_the_whole_plan() {
        let plan = Plan::year_three(1);
        let span = plan.months as u64 * MONTH_NS;
        let last = plan.audit_events - 1;
        let at = START_NS + (last as u128 * span as u128 / plan.audit_events as u128) as u64;
        assert!(at > START_NS + span / 2 && at < START_NS + span);
    }

    #[test]
    fn the_year_three_plan_matches_the_review() {
        let p = Plan::year_three(1);
        assert_eq!(p.companies * p.locations_per_company, 10);
        assert_eq!(p.staff, 100);
        assert_eq!(p.journals * 3, 300_000);
        assert!(p.audit_events >= 2_000_000);
    }
}
