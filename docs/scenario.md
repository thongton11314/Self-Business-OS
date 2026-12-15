# The real-world scenario

One owner's three companies run a full quarter through Business OS, entered the way people would enter it in the app. It is the project's shared test data: every session can load it, check a change against it and extend it, instead of building a new sample each time ([#430](https://github.com/thongton11314/Self-Business-OS/issues/430)). The same scenario runs on staging once development is finished ([#431](https://github.com/thongton11314/Self-Business-OS/issues/431), [0053](decisions/0053-real-scenario-in-the-staging-organization.md)).

- Code: `tests/integration/src/scenario/` (cast in `data.rs`, the run in `mod.rs`, how calls reach a canister in `driver.rs`).
- Test: `tests/integration/tests/scenario.rs` (Rust job, about 3 minutes).
- Version: `SCENARIO_VERSION = 2` (2: one accountant per company, the owner matches the bank statements, #435), seed `0x0431_2026_0901`.

## The business

| Company | Places | Sells |
|---|---|---|
| Lotus Petal Nails & Spa LLC | Plano, Frisco, Richardson | Nail and spa services by point-of-sale file, card tips |
| Golden Crumb Bakery LLC | Deep Ellum (Dallas), South Congress (Austin) | Bakery and coffee by point-of-sale file with 8.25% sales tax; a monthly wholesale invoice to Trinity Grove Café |
| Bluebonnet Books & Tax Co. | Houston office | Bookkeeping by the hour for Magnolia Dental Group, Bayou City Movers and Rice Village Florist |

23 people: the owner adds Avery Quinn (Admin), who invites the leadership (Linh Tran HR, Morgan Ellis finance controller, Priya Nair accountant, Daniel Okafor outside CPA until April 2027). The owner asks HR to hire six location managers; each manager asks HR to hire their two staff. Each person signs in with their own key, opens their invite and is let in.

## The quarter

The organization exists with its owner. Setup runs the week of 24 August 2026; activity runs every day from 1 September to 30 November, and month-end work for November runs to 7 December.

| When | Who | What |
|---|---|---|
| Setup | Owner, Avery, Linh, managers | Admin grant; companies and locations with addresses; job titles with pay ranges and bill rates; business lines; invites, hire requests and approvals; HR adds directory records |
| Setup | Priya, Avery | Vendors, clients, an operating bank account per company, point-of-sale file uploads for the five shops |
| 31 August | Priya, Morgan | $20,000 owner contribution per company, entered and approved (four eyes) |
| 1st of the month | Priya, Morgan | Rent bill per place, approved |
| Mondays | Priya, Morgan | Supply bills (salon supply, flour, dairy) |
| 10th, 15th | Priya, Morgan | Power bills for the shops; Bluebonnet's software bill |
| Weekdays | Ethan, Sofia | Clock in about 9:30 and out about 17:15, tagged to a client |
| Mondays | Ethan, Sofia, Samuel | Last week's timesheets submitted and approved |
| 2nd | Priya | Invoices drafted from last month's approved hours and sent by link |
| 15th | Priya | Golden Crumb's wholesale invoice |
| Evenings | Staff, managers | Small expense claims under the $75 receipt rule, approved the next morning by the manager |
| 21:30 daily | Managers | The day's point-of-sale file (about 40 to 130 sales per shop), posted overnight by the timer |
| 3rd | Priya, owner | Last month's bank statement imported by Priya and matched by the owner as the second person ([0054](decisions/0054-owner-works-every-company-bank-inbox.md)): bill payments, client payments and card deposits (card sales less fees, two days later) |
| 5th | Priya | Close checklist ticked and last month soft-closed |

Version 2 makes 28,891 sales, 127 bills, 12 invoices, 130 clock-ins, 28 approved timesheets, 55 claims, 565 matched bank lines and 9 month closes (about 2,150 update calls). The test pins these numbers.

## What the test checks

- Every step succeeds as the person who makes it (a refusal names the step and the person).
- The canister's invariants: books balance.
- For each company, every account the scenario touches has exactly the balance the scenario works out from its own data (debit minus credit, September to November): bank, card deposits in transit, cash drawers, receivables, payables, employee reimbursements, sales tax, tips, revenue, card fees, rent, power, supplies, cost of goods, software, meals, owner contributions.
- Revenue on the P&L equals point-of-sale sales plus invoices.
- The owner's own company is untouched, and the scenario's accountant can't read it.
- A location manager reads their own place's P&L and is refused another's; staff can't read the books.
- Home opens for all 23 people.

## Run it

```sh
cargo build --workspace --exclude organization --exclude bos-core --exclude integration-tests --target wasm32-unknown-unknown --release --locked
scripts/build-organization.sh
cargo test -p integration-tests --test scenario --locked -- --nocapture
```

To click through it in the browser, start the local replica with the scenario loaded (takes a few minutes), then sign in as the test owner:

```sh
cargo build -p integration-tests --bin e2e_replica
cd frontend && E2E_SCENARIO=1 npx playwright test --ui   # or any e2e spec
```

## On staging (#431)

The same scenario runs on staging from the manual **Scenario on staging** workflow (`.github/workflows/staging-scenario.yml`, `scripts/staging-scenario.sh`, the `scenario_staging` binary). The owner asks for it; it writes to the staging organization and spends about 2 to 3.5T staging cycles (measured 0.85T on PocketIC, which charges like a 13-node subnet; staging's subnet costs 2 to 4 times that, see [hosting-incidents.md](hosting-incidents.md)), and keeps about 170 MB more data, about 10 to 20B cycles a day of storage.

1. Run the workflow with stage **principal**. Its summary shows the runner's sign-in ID. The owner gives it the Admin role at the organization in the app (People, Access). That starts 24 hours later.
2. Run stage **setup**: Avery adds the companies, places, titles and business lines and invites everyone. HR and posting roles given by an Admin start 24 hours later.
3. Run stage **quarter** a day later (about 3 hours; the first run took 3 h 11 min): directory records, vendors, clients and banks, then September to November, then today's clock-ins, then the checks above. The summary lists every check and the invariants; the run fails if any fails.

Each person signs their own calls through icp-cli with a key derived from the staging deploy key ([0062](decisions/0062-staging-scenario-keys-from-the-deploy-key.md)), so the same people come back each stage and nothing is stored in between. The keys are app sign-ins only, never canister controllers; taking the runner's Admin role away in the app stops it.

The network can't move the clock, so the staging run differs from the local one (`Driver::moves_clock`):

| Local run | On staging |
|---|---|
| The clock moves through the quarter | Records keep their dates (bills, invoices, sales files, bank lines, journals, claims); approvals and posts that take the day they happen (claim reimbursements) land on the run's day, so the September to November checks leave them out |
| Ethan and Sofia clock in every weekday; Monday timesheets; hourly invoices from approved hours | Clock times can be at most 24 hours old, so they clock in and out once, on the run's day; no timesheets or invoices from hours |
| The owner asks to hire managers and matches bank lines (0054) | Nobody signs as the owner: Avery invites everyone, and a second accountant (Hoa Bui) matches the bank lines |
| HR's own record is linked by the owner | HR's record stays unlinked until the owner links it |
| The sales timer runs as the clock jumps | The runner waits for the 15-minute timer to post the month's sales days before it matches card deposits |

`tests/scenario_live.rs` rehearses this on a replica that never jumps its clock (each call takes 2 seconds, and only the real 24-hour waits pass between stages), with every check and the invariants, in the Rust job. `tests/scenario_net.rs` runs the setup stage through icp-cli over HTTP against a local replica in live mode; it needs icp-cli, so run it by hand before a staging run:

```sh
npm i -g @icp-sdk/icp-cli@1.10.0
ICP_BIN=$(command -v icp) cargo test -p integration-tests --test scenario_net -- --ignored
```

If a stage stops partway (a network error, say), its records stay; the summary names the step. Run the setup stage again after a stop: it reuses the companies, places, job titles and business lines already there by name (including the owner's own titles of the same name) and skips people who already have access. The first staging run (Dec 15) stopped this way on a job title name staging already had.

### First staging run (2026-12-15)

Setup and the quarter both passed on staging ([setup run](https://github.com/thongton11314/Self-Business-OS/actions/runs/49616903836), [quarter run](https://github.com/thongton11314/Self-Business-OS/actions/runs/49623039416)): every check above and the invariants.

- **What it made:** 3 companies, 6 locations, 23 people, 28,718 sales, 127 bills, 3 invoices, 64 claims (all approved), 560 matched bank lines, 9 month closes and 2 clock-ins. That took 1,754 update calls.
- **Time:** the quarter took 3 hours 11 minutes. Most of that was waiting for the 15-minute sales timer.
- **Cycles:** the quarter cost about 0.13T of cycles. The organization canister went from 5.755T at 19:13Z to 5.625T at 23:24Z, far under the 2 to 3.5T estimate. Data grew from 102 MB to 156 MB.
- **Roles:** the owner's own grants now start at once ([0063](decisions/0063-owner-direct-grants-start-at-once.md)). To skip the 24-hour wait, the owner gave the runner Global Admin and re-gave the 9 waiting HR and accountant grants from their own account, then cancelled the waiting copies. Grants given by the runner still wait 24 hours.
- **Setup fixes:** setup stopped twice on a job title staging already had, whose name differed only in capitals. It now reuses titles and lines whatever their case (#492, #496).

## Finding scenario records

Everything is made up: names, `example.com` emails and invented street numbers in real Texas cities. Scenario companies have tax ids starting `99-0431`, so on staging they can be found (and later archived) by that prefix. Invoices carry the `scenario` sales ids and vendor references (`RENT-PLANO-2026-09`, `GW-2026-09-07-plano` and so on).

## What the scenario found

| Finding | What happens | Follow-up |
|---|---|---|
| With one accountant, imported bank files couldn't be matched | The person who imports a file can't file its lines (#211), and the owner's organization grant didn't reach a company's bank inbox, so nobody could | Fixed by [#435](https://github.com/thongton11314/Self-Business-OS/issues/435) ([0054](decisions/0054-owner-works-every-company-bank-inbox.md)): the owner now matches Priya's statements |
| HR approves a hire but can't let a link-invited hire in | Letting someone in needs `access.grant`; the scenario has Avery let managers in and each manager let in their staff | Works as designed; noted for the access review |
| An Admin can't hire | Admins have no `people.staffing`; leadership is invited by Avery and their records are added by HR | Works as designed |
| Nobody adds their own directory record | HR can't link a record to their own sign-in; the owner adds Linh's | Works as designed |
| A CPA invite needs an end date | The scenario gives the CPA access until 30 April 2027 | Works as designed |
| An Admin can't add directory records | On staging (nobody signs as the owner) HR's own record can't be linked by anyone else | Works as designed; the owner links it |
| Clock times can't be backdated past 24 hours | A quarter of hours can't be entered after the fact, so invoices from hours can't be shown on staging | Missed punches (phone work) may change this |

## Extending it

- Add a flow to `run_day` (or setup) as the person who would do it, and post its effect on the books with `Expected::post` so the balance checks cover it.
- Keep it deterministic: draw every random number from the scenario's `Rng`, never from the clock or the canister.
- Update the pinned counts in `tests/scenario.rs`, bump `SCENARIO_VERSION` and update this page in the same PR.
- Ideas for version 2: cash drawer closes and deposit bags, petty cash, payroll registers, refunds, Square sales and bank feeds with mocked outcalls, budgets, a hire who leaves.
