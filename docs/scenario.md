# The real-world scenario

One owner's four companies run a full quarter through Business OS, entered the way people would enter it in the app. It is the project's shared test data: every session can load it, check a change against it and extend it, instead of building a new sample each time ([#430](https://github.com/thongton11314/Self-Business-OS/issues/430)). The same scenario runs on staging once development is finished ([#431](https://github.com/thongton11314/Self-Business-OS/issues/431), [0053](decisions/0053-real-scenario-in-the-staging-organization.md)).

- Code: `tests/integration/src/scenario/` (cast in `data.rs`, the run in `mod.rs`, how calls reach a canister in `driver.rs`).
- Test: `tests/integration/tests/scenario.rs` (Rust job, about 3 minutes).
- Version: `SCENARIO_VERSION = 9` (9: the owner's company rules for Plano and Frisco end with signing Lotus Petal's tips policy, and Jessica does it on her phone, #645; 8: a tips policy at each salon company, signed by its staff on their phones, #588; 7: keys, aprons and a supplies card handed out at the Lotus Petal salons, #586; 6: two training programs from board 107, #625; 5: two announcements from board 114, one read count, #628; 4: the screens version 3 left empty, see below, #564; 3: a bar company, map pins, shop shifts and clock-ins, cash drawers, bank-feed-style lines with a fee rule, a move, next year's budgets, #555; 2: one accountant per company, the owner matches the bank statements, #435), seed `0x0431_2026_0901`. Version 3's flows live in `shop.rs` and draw from their own random stream; version 4's live in `extras.rs` and draw none.
- Checklists for clicking through each feature on the local replica: [scenario-checklists.md](scenario-checklists.md).

## The business

| Company | Places | Sells |
|---|---|---|
| Lotus Petal Nails & Spa LLC | Plano, Frisco, Richardson | Nail and spa services by point-of-sale file, card tips |
| Golden Crumb Bakery LLC | Deep Ellum (Dallas), South Congress (Austin) | Bakery and coffee by point-of-sale file with 8.25% sales tax; a monthly wholesale invoice to Trinity Grove Café |
| Bluebonnet Books & Tax Co. | Houston office | Bookkeeping by the hour for Magnolia Dental Group, Bayou City Movers and Rice Village Florist |
| Lone Star Taproom LLC (v3) | Lower Greenville (Dallas), Magnolia (Fort Worth) | Drinks and bar food in the evening by point-of-sale file, 8.25% sales tax, card tips around 20%; closed Mondays |

Every place has a map pin where its invented address would be (set by Avery in setup).

29 people: the owner adds Avery Quinn (Admin), who invites the leadership (Linh Tran HR, Morgan Ellis finance controller, Priya Nair accountant, Daniel Okafor outside CPA until April 2027). The owner asks HR to hire eight location managers (Jake Whitfield and Carmen Ruiz run the bars); each manager asks HR to hire their two staff. Each person signs in with their own key, opens their invite and is let in.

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
| Setup (v3) | Priya, owner | A rule files the bank's $15 "MONTHLY MAINTENANCE FEE" to Bank fees (6700); the owner approves it as the second person, so it files imported lines too |
| Setup (v3) | Shop managers | A "Front counter" drawer with a $200 float per shop |
| After each file (v3) | Shop managers | Blind drawer count: 7 in 10 exact, the rest up to $9 over or short (posts by itself); Frisco on 17 October ($23.50 short) and Lower Greenville on 21 November ($15 over) wait for the owner, who accepts them at 8:15 the next morning. The bag (count less float) is deposited the next day and matched in the statement |
| 23:45 daily (v3) | Bar managers | The bar's point-of-sale file after last call (about 60 tabs, more Thursday to Saturday), then the drawer |
| Fridays from 30 October (v3) | Shop managers | Next week's shifts planned and published: salons 10 to 6 (Sunday 12 to 5), bakers 5:30 to 1:30, baristas 6:30 to 2:30, bars 4 to 11:30; five shifts each, except Diego Santos's six 7.5-hour mornings (overtime) |
| November shifts (v3) | Shop staff | Clock in and out against the shifts: most within 8 minutes early to 4 minutes late, about 6% at 4 minutes, 8% 6 to 25 minutes late, 2% no-shows; Mai Nguyen's first shift a second inside the 5-minute grace, her second a second past it |
| 9 November (v3) | Linh | Moves Jessica Lam from Plano to Frisco from Monday 16 November (her Plano access ends, Frisco's starts that midnight) |
| 7 December (v3) | Shop managers, owner | 2027 budget started from 2026 plus 5% and submitted; the owner approves six and sends Richardson back ("Rent goes up in March") |
| 7 December (v3) | Morgan | Saves a what-if: a third Golden Crumb in Houston Heights from April, half on a loan at 8% |
| 7 December (v3) | Linh | Starts the "Fall 2026" review cycle (September to November; self reviews due 14 December, reviews 21 December): each person gets a self-review task and their reviewer a review task. Review text is sealed with vetKeys in the browser, so the scenario writes none |
| 7 December (v4) | Owner | A twice-a-month pay schedule for every company; margin targets and cash floors on Home |
| 7 December (v4) | Anh Le, Thu Ha, Emily Chen; their managers | Time off: Anh's holiday week (Dec 21 to 24) and Thu's sick day (Dec 3) approved; Emily's January week left waiting for Marcus |
| 7 December (v4) | Brianna Cole, Olivia Grant; their managers | Missed clock-ins: Brianna's early Saturday sent back by Kevin ("ask me before coming in early"); Olivia's delivery morning left waiting for Rosa |
| 7 December (v4) | Owner, Tina, Jake | Directives: Plano's holiday hours (Tina answers); a second ice machine for Lower Greenville (open) |
| 7 December (v4) | Priya, Morgan | November's bank statement agreed for every company (statement end = $20,000 opening plus every line and fee through November) and signed off |
| 7 December (v4) | Priya | A $300 petty cash tin at each salon, topped up from the bank and counted; Frisco's count is $13.50 short and waits for review |
| 7 December (v4) | Salon and bakery managers | Nine regular customers, some with marketing consent |
| 7 December (v4) | Owner | Bluebonnet's 16 to 30 November pay period approved, marked sent to the provider, its register (IDs BB-101, BB-102) imported and posted on 4 December: both bookkeepers get a pay stub |

Days that aren't usual, for the "same weekday" comparisons on Sales: a stormy Tuesday (13 October, 60% everywhere), the bars' night before Thanksgiving (25 November, 180%), Thanksgiving (salons closed, bakeries 180%, bars 60%) and Black Friday at the salons (130%).

Bank lines read the way a bank feed words them (Plaid sandbox style): `PRAIRIE COMMERCIAL PROP DES:ACH PMT ID:00012`, `MAGNOLIA DENTAL GROUP DES:PAYMENT`, `BANKCARD MERCHANT DEP DES:SETTLEMENT`, `DEPOSIT BRANCH 0412`, `MONTHLY MAINTENANCE FEE`. They still arrive by statement file; real Plaid outcalls need mocked outcalls and are a follow-up.

Version 3 makes 41,203 sales, 165 bills, 12 invoices, 130 bookkeeper clock-ins and 279 shop clock-ins against 288 published shifts, 28 approved timesheets, 63 claims, 607 drawer closes (2 reviewed by the owner), 1,352 matched bank lines and 12 filed by the fee rule, 12 month closes, 1 move, 7 budgets, 1 what-if and 29 open reviews (about 4,830 update calls, about 7 minutes). Version 4 adds 3 time-off requests (2 approved), 2 time fixes, 2 directives (1 answered), 4 signed-off bank months, 3 petty cash funds, 9 customers, 4 Home targets, 4 pay schedules and 1 posted pay period with 2 stubs. Version 5 adds 2 announcements (Holiday hours to everyone from the owner, New glove rule to Plano from its manager) and 3 confirmed reads; Jessica, moved to Frisco, sees only the first. Version 6 publishes 2 training programs (Tool cleaning and disinfection for Plano and Frisco from the owner, Front desk for Plano from its manager). Version 7 adds 12 items handed out at the three Lotus Petal salons (a supplies card each manager keeps, a front door key, and an apron per technician). Version 8 adds a tips policy at each salon company, signed by its 6 technicians on their phones. Version 9 publishes a third training program (6 more copies), Company rules and tips policy, whose last step is signing the tips policy; Jessica reads the rules and signs, and since she signed that version in version 8 it isn't signed twice. Version 10 (#676, [0092](decisions/0092-customers-on-sales-files.md)) puts made-up regulars on the salons' and bakeries' sales files: 150 to 300 per place (`scenario/regulars.rs`), coming weekly, every two weeks, monthly, every two months or once, a few weekly and two-weekly regulars stopping after 10 October, for 4,905 customer visits. Emails are at example.com and phones in 555-0100 to 555-0199; some families share a phone. Who comes in on a day has its own seeded generator, so the sales and balances are the same as version 9. Version 11 (#676, `scenario/upkeep.rs`) adds what keeps the shops running, at 18:00 on the last day and in the staging catch-up, dated from that day: three new hires approved and waiting to open their invites (Vy Hoang at Frisco, Marisol Vega at Deep Ellum, Caleb Price at Fort Worth) and Jordan Blake waiting for HR; Kayla Moss, a server at Greenville, resigned with two weeks' notice (her offboarding checklist opens and she leaves the schedule); nine license and permit types (manicurist, esthetician, salon establishment, food handler, food manager, food establishment, TABC seller-server, TABC mixed beverage, QuickBooks ProAdvisor), each holder's license from the card, Mai Nguyen's due in 21 days, Richardson's salon license expired 12 days ago and Luis Herrera's TABC certificate missing; keys, uniforms, cards and equipment at every place (a stand mixer at each bakery, a card reader at each bar, a laptop and key fob per bookkeeper); and repeating bills: every place's rent from the first of next month, LedgerCloud monthly, a bakery's weekly dairy order for 26 weeks and a bar's weekly keg order, paused. A manager scheduling someone whose license is missing or expired confirms the warning, as on the screen. The license types are plain data (`LICENSE_TYPES`), so they follow the app when types become editable. Version 12 (#676) adds the business's two loans (`upkeep::LOANS`): a draft-system equipment loan from Trinity Valley Bank and a line of credit from Prairie Commercial Bank, and at each shop an open Saturday shift its manager posts, one of their staff asking for it, and that person's availability (Sundays off, at most 32 hours a week). The test pins these numbers.

## What the test checks

- Every step succeeds as the person who makes it (a refusal names the step and the person).
- The canister's invariants: books balance.
- For each company, every account the scenario touches has exactly the balance the scenario works out from its own data (debit minus credit, September to November): bank, card deposits in transit, cash drawers, receivables, payables, employee reimbursements, sales tax, tips, revenue, card fees, rent, power, supplies, cost of goods, software, meals, owner contributions.
- Revenue on the P&L equals point-of-sale sales plus invoices.
- The owner's own company is untouched, and the scenario's accountant can't read it.
- A location manager reads their own place's P&L and is refused another's; staff can't read the books.
- Home opens for all 29 people.
- (v3) Every place has its pin on the locations map, at its coordinates.
- (v3) Team hours for November: each shop person's on-time, late and no-show counts equal the scenario's own, and overtime is within a minute a shift of it (each call moves the replica's clock a hair); the six-morning baker has at least 20 hours of overtime; a second inside the grace is on time and a second past it late.
- (v3) The move is on Jessica's record and her clock offers only Frisco.
- (v3) No drawer close waits for the owner; cash drawers (1050) empty into bags every night, and bags, over and short (6950) and bank fees (6700) are in the balance checks.
- (v3) 2027 budgets: approved at six shops, sent back at Richardson.
- (v3) HR's "Fall 2026" review cycle is open.
- (v4) Something waits in Tasks: a time-off request for Marcus, a time fix for Rosa, an open directive for Jake.
- (v4) November's bank statement is signed off for every company, at a statement balance equal to the books.
- (v4) A bookkeeper sees their 16 to 30 November pay stub.
- (v4) Everything is dated December, so the September to November balance checks don't move.
- (v10) Each salon and bakery's loyalty screen shows at least 100 customers, more visits than customers in the last 12 months, and at least one customer at risk.
- (v11) Every company has license types, a repeating bill for every place and something handed out at every place; licenses are on file with Luis Herrera's missing; Joining and leaving shows the approved hires and Kayla Moss leaving.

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

The replica's clock jumps to the real date when it goes live. To have this week's sales, drawers and clock-ins too, carry the shops' days on to yesterday: `E2E_SCENARIO_UNTIL=2026-12-15` (or `e2e_replica <owner> --scenario --until=2026-12-15`). Only the plain load is pinned and checked.

### Three years of history, on demand (#676)

`scenario_3_years` loads the same business with every shop's sales and regulars from 1 January 2024 to 31 July 2026 before the quarter starts (no drawer counts in the history), then runs the quarter and every check. It feeds the insights' year-on-year view and the loyalty repeat-rate figures. History stops in July so the August to November balance checks read only the quarter.

```sh
cargo test -p integration-tests --locked --test scenario_3_years -- --ignored --nocapture
```

It is not in CI: on a local replica it takes about 40 minutes, about 428,000 sales and 54,000 customer visits in about 11,300 update calls. Loading it on staging would spend cycles for every one of those calls: measured on 2026-12-17 by loading 2 months of history next to none (0.58T cycles and 45 MB for 61 days), all 31 months come to about 6.6 to 9T cycles ($9 to $13) once, plus about 0.7 GB of storage ($0.75 a month). It needs the owner's go first.

## On staging (#431)

The same scenario runs on staging from the manual **Scenario on staging** workflow (`.github/workflows/staging-scenario.yml`, `scripts/staging-scenario.sh`, the `scenario_staging` binary). The owner asks for it; it writes to the staging organization and spends about 2 to 3.5T staging cycles (measured 0.85T on PocketIC, which charges like a 13-node subnet; staging's subnet costs 2 to 4 times that, see [hosting-incidents.md](hosting-incidents.md)), and keeps about 170 MB more data, about 10 to 20B cycles a day of storage.

1. Run the workflow with stage **principal**. Its summary shows the runner's sign-in ID. The owner gives it the Admin role at the organization in the app (People, Access). That starts 24 hours later.
2. Run stage **setup**: Avery adds the companies, places, titles and business lines and invites everyone. HR and posting roles given by an Admin start 24 hours later.
3. Run stage **quarter** a day later (about 3 hours; the first run took 3 h 11 min): directory records, vendors, clients and banks, then September to November, then today's clock-ins, then the catch-up below, then the checks above. The summary lists every check and the invariants; the run fails if any fails.
4. Optional, stage **history** (#676): the shops' sales files and their made-up regulars for 1 January to 31 July 2026, so Insights and loyalty have the year behind them. The same stage then fills 1 August to 30 November the same way for any day without sales: August had none anywhere, and the bar company's first load stopped after September, so its October and November come in here (its wages and bills for those months stay missing; the gap shows as revenue without those costs). It skips any day a company already has sales for, so a stopped run can be started again. The owner approved loading 2026 only on 2026-12-17 (about 2T cycles, about $3, plus about 160 MB, about $0.20 a month); the full three years stay a local test.

Each person signs their own calls through icp-cli with a key derived from the staging deploy key ([0062](decisions/0062-staging-scenario-keys-from-the-deploy-key.md)), so the same people come back each stage and nothing is stored in between. The keys are app sign-ins only, never canister controllers; taking the runner's Admin role away in the app stops it.

The network can't move the clock, so the staging run differs from the local one (`Driver::moves_clock`). Version 3 on staging adds the bar company, map pins, drawers and the fee rule, but skips past shifts, clock-ins and drawer counts (both must happen on the day), the move (its first day is past) and the budgets (the owner decides them). On an organization that already holds an earlier version, the quarter stage loads only the companies with no bank account yet (`not_loaded_yet`), so earlier months, bills and statements are never doubled; people who already have access get the same role at the new company, and directory records are reused by name. `scenario_live` rehearses exactly that: the first three companies, then the bar alone, then a run that loads nothing. The owner chose this way to add version 3 to staging on 2026-12-16 (#555).

**Catch-up (#571).** A signed-in walk-through of staging (2026-12-16) found screens with nothing to show, because staging holds version 2 and the later flows ran on the local replica only. After loading new companies, the quarter stage now runs `catchup.rs` for every company whose quarter is in, dated from the run's own day. Each step looks first and skips what is there, so a second run adds nothing:

- The past six days' shop shifts are planned and published, and the hours are entered from the paper sign-in sheet as time fixes the managers approve (fixes are the app's way to add past time, up to 7 days back). Team hours then shows hours and on-time rates.
- Wages for the month so far: one journal per company, with a wages and payroll-tax line per place (each person's scheduled hours at their rate, managers 40 hours a week, 7.65% employer taxes) paid from the bank. The accountant enters it and the finance controller approves it, so labor cost and margins read right.
- This month's point-of-sale files from the 1st to yesterday, so Sales has the current month.
- Bluebonnet invoices each hourly client for last month's bookkeeping.
- The same customers, petty cash and Fall 2026 review cycle as version 4 (reviews due 7 and 14 days out). Time off asked ahead, waiting for the managers. 2027 budgets submitted at every shop.
- Last month's bank reconciliation is prepared and signed off where no lines wait for review. Staging's statements were imported from the same lines the books hold, so the statement balance is taken as the books' balance.
- Version 11's hires, leaver, licenses, keys and equipment, and repeating bills, dated from the run's day. After Kayla Moss's last day the catch-up leaves her off the schedule and the Home check, and a manager confirms the license warning for anyone whose license is missing or expired.
- The owner's part of the local run's last day, by the runner (a Global Admin holds every owner power, 0086), each skipped once it's there (#676, `extras::fill_live`): the two directives (a due date already past moves a week out), the two announcements (a reader whose directory record isn't linked to their sign-in can't confirm), the training programs and the company rules, the Home targets, the pay schedules and Bluebonnet's 16 to 30 November payroll (when it has approved time). The 2027 budgets the managers submit are decided as locally (Richardson sent back), and Morgan Ellis saves the Houston Heights what-if.
- On staging a step that stops (an error from the app) is noted and the next step runs; the run then fails naming every step that stopped, so one run loads all it can. A hire whose pay is outside the job title's range (staging may reuse the owner's own titles, with other ranges) is approved by the runner, as the owner would.
- Loans (Accounting › Loans; also locally, version 12): a draft-system equipment loan and a line of credit, entered by the owner (the runner on staging).
- Left for the owner, because only the owner may do them: pay schedules and payroll registers, budget and directive decisions, and Home targets.

A company whose people's access hasn't started yet (the runner's grants start 24 hours later) waits for the next run: the quarter stage says so, loads the rest and runs the catch-up for the companies that are in. So the catch-up can run the same day as a setup, for the companies already there. `scenario_live` runs the quarter the day of setup (nothing loads), then the first three companies with the catch-up, then the bar, then checks that a further run adds nothing.

| Local run | On staging |
|---|---|
| The clock moves through the quarter | Records keep their dates (bills, invoices, sales files, bank lines, journals, claims); approvals and posts that take the day they happen (claim reimbursements) land on the run's day, so the September to November checks leave them out |
| Ethan and Sofia clock in every weekday; Monday timesheets; hourly invoices from approved hours | Clock times can be at most 24 hours old, so they clock in and out once, on the run's day; no timesheets or invoices from hours |
| The owner asks to hire managers and matches bank lines (0054) | Nobody signs as the owner: Avery invites everyone, and a second accountant (Hoa Bui) matches the bank lines |
| HR's own record is linked by the owner | HR's record stays unlinked until the owner links it |
| The owner reads the tips policies and the regulars | HR writes and reads the tips policies (locally too) and each manager reads their place's regulars: the scenario's owner sign-in has no access on staging (2026-12-18) |
| The sales timer runs as the clock jumps | The runner waits for the 15-minute timer to post the month's sales days before it matches card deposits |

`tests/scenario_live.rs` rehearses this on a replica that never jumps its clock (each call takes 2 seconds, and only the real 24-hour waits pass between stages), with every check and the invariants, in the Rust job. `tests/scenario_net.rs` runs the setup stage through icp-cli over HTTP against a local replica in live mode; it needs icp-cli, so run it by hand before a staging run:

```sh
npm i -g @icp-sdk/icp-cli@1.10.0
ICP_BIN=$(command -v icp) cargo test -p integration-tests --test scenario_net -- --ignored
```

If a stage stops partway (a network error, say), its records stay; the summary names the step. Run the setup stage again after a stop: it reuses the companies, places, job titles and business lines already there by name (including the owner's own titles of the same name) and skips people who already have access. The first staging run (Dec 15) stopped this way on a job title name staging already had. The setup stage also prints each scenario person's grants and the audit log's access, role, owner, handover, sign-in move and person changes since 16 December (read-only; real people show as "a real person", since the logs are public), so someone who lost access shows who ended it; it also gives back any default permission a built-in role the scenario uses has lost, keeping anything added (the Finance controller role lost sales.read on 17 December; the owner said to go ahead on 18 December); it re-invites them, and their access starts 24 hours later (#676: the finance controller's access went missing on 17 December).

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
- Still empty after version 4 (ideas for version 5): written and signed performance reviews and month review write-ups (text sealed in the browser or written by Ask), petty cash purchases and paid-outs (need a receipt upload), refunds, Square sales and Plaid feeds with mocked outcalls, a hire who leaves, booking (#520), loans, repeating bills, dashboards and saved views, Compare locations groups.
