# Scenario checklists: validate a feature on the local replica

After a merge, open the app on the real-world scenario ([scenario.md](scenario.md), version 3) and tick the list for the feature that changed. The automated checks in `tests/scenario.rs` cover the numbers; these lists cover what a person sees. Everything is made-up data on a local replica; nothing here touches staging ([0052](decisions/0052-staging-deploys-for-big-updates.md), [0053](decisions/0053-real-scenario-in-the-staging-organization.md)).

## Start the replica

```sh
cargo build --workspace --exclude organization --exclude bos-core --exclude integration-tests --target wasm32-unknown-unknown --release --locked
scripts/build-organization.sh
cargo build -p integration-tests --bin e2e_replica
cd frontend && E2E_SCENARIO=1 E2E_SCENARIO_UNTIL=<yesterday> npx playwright test --ui
```

Loading takes several minutes. You are signed in as the owner of Riverbend Holdings, who sees all four companies. `E2E_SCENARIO_UNTIL` carries the shops' sales, drawers and clock-ins on to yesterday so Today and this-week screens have numbers; leave it out to stop at 30 November. To see the app as another role, the browser tests can only sign in as the owner, so read other roles' views through the PocketIC checks (`check.rs`) or extend them there.

Key facts to look for are in **bold**; dates are in 2026.

## Places and the map (#102, #501, #531)

- [ ] Locations lists **8 places in 4 companies**: Lotus Petal (Plano, Frisco, Richardson), Golden Crumb (Deep Ellum, South Congress), Bluebonnet Houston Office, Lone Star Taproom (Lower Greenville, Magnolia).
- [ ] Every place has a pin on the open map at its address: six around Dallas and Fort Worth, one in Austin, one in Houston.
- [ ] Each pin's panel shows the month's revenue and a health dot with its reason.

## Sales and usual days (#540)

- [ ] Sales › Today with the period set to a day: one sentence against the same weekday last week.
- [ ] **Tuesday 13 October** (storm) reads well below a usual Tuesday at every shop.
- [ ] **Wednesday 25 November**: the two bars read far above a usual Wednesday.
- [ ] **Thursday 26 November** (Thanksgiving): salons have no sales; bakeries are well above usual.
- [ ] **Friday 27 November**: salons above a usual Friday.
- [ ] Bars show no sales on Mondays; Thursday to Saturday are their best nights.

## Cash drawers (#92)

- [ ] Sales › Cash at any shop: a "Front counter" drawer with a **$200 float**, a close every open night.
- [ ] Frisco **17 October**: closed **$23.50 short** with the note "Gave change for a $50 as if it were a $100", reviewed by the owner the next morning.
- [ ] Lower Greenville **21 November**: **$15 over**, note about a tab already closed on card, reviewed by the owner.
- [ ] Nothing waits in the owner's drawer review; small differences posted to cash over and short (6950) by themselves.
- [ ] Each bag shows deposited (matched in the bank statement the next day as `DEPOSIT BRANCH 0412`).

## Bank (#87, #89)

- [ ] Bank inbox: September to November statements fully matched; lines read like a bank feed (`PRAIRIE COMMERCIAL PROP DES:ACH PMT`, `BANKCARD MERCHANT DEP DES:SETTLEMENT`, client names with `DES:PAYMENT`).
- [ ] Bank › Rules: each company has an approved rule for `MONTHLY MAINTENANCE FEE` to Bank fees (6700), with 3 lines filed.
- [ ] Reconcile: each month's statement balance agrees for each company.

## Team hours (#535)

- [ ] People › Time › Team hours, period this year or November: shop staff show worked hours against scheduled, on-time rate, late starts and a few no-shows.
- [ ] **Diego Santos** (Deep Ellum baker) shows about **5 hours of overtime a week** in November.
- [ ] **Mai Nguyen**: her first November shift counts on time (a second inside the 5-minute grace), her second late (a second past it).
- [ ] Bookkeepers Ethan and Sofia show hours but no shifts.
- [ ] Filter by place and by name; the CSV export downloads and appears in the audit trail.
- [ ] With `E2E_SCENARIO_UNTIL`, This week shows the current week's shifts.

## Schedules (#461)

- [ ] Time › Schedule at a salon: published weeks from **2 November**, salons 10 to 6 (Sunday 12 to 5), each person five shifts.
- [ ] Bars: 4 PM to 11:30 PM, nothing on Mondays. Bakeries: bakers 5:30 AM, baristas 6:30 AM.

## Moving people (#524)

- [ ] People › Jessica Lam: a move from **Plano to Frisco from 16 November**, asked by Linh Tran on 9 November, reason "Frisco is short a nail technician on weekends".
- [ ] Plano's schedule has Jessica up to 15 November; Frisco's from 16 November.

## Plans (#541)

- [ ] Insights › Plans: one card per place; for 2027, **six shops approved** and **Richardson sent back** with "Rent goes up in March; add it before I approve".
- [ ] Each approved budget starts from 2026's actual months plus 5%.
- [ ] What-if: "Third Golden Crumb in Houston Heights" saved by Morgan Ellis (opens April 2027, $180,000 up front, half on a loan at 8% over 5 years).

## Performance reviews (#536)

- [ ] People › Reviews › Team: the **Fall 2026** cycle (September to November) with a review open for each person and none done yet.
- [ ] A review shows the period's hours, overtime, on-time rate and no-shows from Team hours (try Diego Santos and Mai Nguyen).

## Books and reports (#96, #97, #98)

- [ ] Reports › P&L for the organization, September to November: revenue for all four companies; Lone Star Taproom has bar revenue and cost of goods from Trinity Beverage Distributors.
- [ ] Balance sheet: cash drawers (1050) near zero at month ends, deposits in transit small.
- [ ] Periods: September to November soft-closed for every company.

## Home and Tasks (#100, #104)

- [ ] Home shows cash, this month against last and location health for all eight places.
- [ ] Tasks: no waiting drawer reviews or budgets (all decided in the run).
- [ ] (v4) Home shows each company's margin target and cash floor (Lotus 18%, $25,000).
- [ ] (v4) Tasks as Marcus Reed: Emily Chen's January vacation to decide. As Rosa Delgado: Olivia Grant's missed clock-in on 6 December. As Jake Whitfield: the owner's ice machine directive.

## Time off and time fixes (#396, #459)

- [ ] People › Time (or Tasks) as Kevin Pham: Anh Le's 21 to 24 December approved. As Rosa Delgado: Thu Ha's sick day on 3 December approved.
- [ ] As Emily Chen: Me › time off shows her 4 to 8 January request waiting.
- [ ] Time fixes in People › Time as Kevin Pham: Brianna Cole's 5 December 9:00 to 10:30 sent back with his note; as Rosa Delgado: Olivia Grant's 6 December 8:00 to 9:30 waiting.

## Directives (#104)

- [ ] Insights › Directives and reviews as the owner: two directives, Plano's holiday hours answered by Tina Vo, Lower Greenville's ice machine open until 18 December.

## Bank reconciliation (#89)

- [ ] Bank › Reconcile for each company, November: prepared by Priya Nair, signed off by Morgan Ellis, statement equal to the books, no lines to review.

## Petty cash (#199)

- [ ] Expenses › petty cash at Plano, Frisco and Richardson: a "Front desk tin" topped up with $300 and counted.
- [ ] Frisco's count is $13.50 short and waits for someone other than Priya to review; Plano's is exact, Richardson's $2 short posted to over and short.

## Customers (#520)

- [ ] Sales › Customers as Tina Vo: Ashley Turner (marketing yes) and Monica Lee (phone only, no marketing). Bakeries have their own regulars.
- [ ] (v10) Sales › Customers at Plano: about 150 to 300 made-up regulars with visits, emails at example.com, a few phone-only; two first names on one 555-01xx phone are two people.
- [ ] (v10) Loyalty for Plano: repeat rate, visits per customer, lifetime value, new versus returning by month, and an at-risk list of regulars who stopped coming in October.
- [ ] (v10) Sales › Import a file at a file place with Customer ID, Customer Name, Email and Phone columns: the result says how many customers were linked; importing it again links nobody new.

## Joining and leaving, licenses, keys and repeating bills (v11, #676)

- [ ] People › Joining and leaving as Linh Tran: Vy Hoang (Frisco), Marisol Vega (Deep Ellum) and Caleb Price (Fort Worth) approved, waiting to open their invites; Jordan Blake (Houston) waiting for HR's approval; Kayla Moss (Greenville) leaving in two weeks with her offboarding checklist.
- [ ] People › Licenses: manicurist, esthetician, food handler, food manager, TABC seller-server and ProAdvisor licenses for current staff; Mai Nguyen's due within a month; Richardson's salon establishment license expired; Luis Herrera's TABC certificate listed as missing.
- [ ] Scheduling Luis Herrera at Fort Worth warns about the missing license and asks to confirm.
- [ ] Keys and equipment at Deep Ellum: supplies card, walk-in cooler key and stand mixer with Marcus Reed, back door key and chef coats with the staff. Houston: a laptop and key fob per bookkeeper. Greenville: liquor cage key and card reader with Jake Whitfield.
- [ ] Bills › Repeating: each place's rent from the first of next month; LedgerCloud monthly at Houston; Hill Country Dairy weekly for 26 weeks at Deep Ellum; Trinity Beverage weekly at Greenville, paused.

## Payroll (#259, #261, #262)

- [ ] People › Payroll as the owner, Bluebonnet: twice-a-month schedule; 16 to 30 November approved, sent to the provider, register imported and posted on 4 December.
- [ ] Ethan Brooks and Sofia Ramirez each see a pay stub for 16 to 30 November.
- [ ] Other companies show the schedule and an open period (their shop time isn't approved as timesheets).

## Adding a checklist

When a feature joins the scenario, add its flow in `tests/integration/src/scenario/` (see [Extending it](scenario.md#extending-it)) and a short list here: who, which screen, and what the data should show, with the dates or names that make it easy to find.
