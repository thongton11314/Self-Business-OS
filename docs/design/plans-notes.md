# Plans notes (Release 2)

Approved mockups: boards 31 to 36 ([0035](../decisions/0035-release-2-plans-oversight-mockups.md)).

## Budgets by month (#311, board 31)

- **One budget per office or location and fiscal year**, in versions (`budget`, `budget_line`, migration 63). Amounts are whole cents per revenue or expense account and month, never negative, at most $100 million a month.
- **A company's budget** is the sum of its offices' and locations' newest approved versions (`company_budget`). Company lines such as rent or loans go on the head office.
- **Who:** `budget.draft` drafts (location managers at their location, accountants at their company, the owner). `budget.approve` approves (the owner by default). Both are owner-only permissions on the Roles screen. Anyone who can read the unit's reports or books can read its budget; staff can't.
- **Flow:** draft or sent back → submitted (the owner gets an email and a Budget task) → approved, or sent back with a required note (the drafter gets an email when they have a work email). Only one open version at a time.
- **Locking:** an approved or replaced version can't change; database triggers refuse it even outside the code. A change starts the next version, copied from the newest; approving it replaces the old approved one.
- **Fill from last year:** last year's actual net per account and month from `balance` (revenue: credits minus debits; expenses: debits minus credits), changed by -100% to 200%, rounded to whole dollars. A month with a net below zero stays empty.
- **Screen:** Plans (`/plans`, linked from Reports and from the Budget task): unit and year pickers, the grid with Money in, Money out and Net, a Year column that spreads a yearly amount evenly (whole dollars, the rest in the last month), versions and the approval steps.
- Budgets are plans only: nothing posts to the books. Budget vs actual (#312) reads the newest approved version.

## Budget versus actual (#312, board 32)

- **Comparison** (`budget_vs_actual`): for a company (every place the caller may read) or one place, a month or the fiscal year to date. By category: actual against the newest approved budget per account, expenses marked when over by the threshold. By place: budgeted and actual profit, the difference, and the margin against plan in points; places without an approved budget say "No approved budget". Revenue under plan is not "over".
- **Health dot:** green, amber when the margin is under plan by the amber points (default 5), red by the red points (default 10). No dot without a budget or revenue.
- **Alerts:** the hourly Home timer records each expense category of this month that passes its monthly budget by the threshold (default 10%) once (`budget_alert`, migration 64). Each records an audit event and gives the place's location managers one reminder task. Home shows it to anyone who can read that place's budget, and the Monday digest lists it with any note. Lowering the threshold later doesn't remove alerts already recorded.
- **Notes:** whoever drafts the place's budget adds a note to an over-budget month from Plans, Budget vs actual.
- **Thresholds:** the owner sets them once for every place (1 to 100% over; amber 1 to 50 points; red above amber), audited.

## 13-week cash forecast (#313, board 33)

- **Weeks:** 13, from this Monday in the company's time zone (the organization's for all companies combined). Cash today is the 1000 to 1099 accounts.
- **Known:** open client invoices by due date and unpaid bills (credits subtract), overdue ones in week 1; loan payments monthly on their day for viewers of the whole organization (as the Release 1 outlook). Payroll comes from the budget's wage lines, not a separate schedule.
- **From budget:** each month's approved budget (every place of the company) is spread over its days in last year's daily pattern of posted revenue and expenses (364 days back, same weekday), or evenly without history; only days from today count. A week's "from budget" is that week's budget less what is already known, never below zero.
- **No approved budget:** the screen shows the bills-and-invoices outlook and says so.
- **Range:** the mean monthly gap between actual and budgeted net over the last 12 full months with an approved budget, growing with the weeks ahead (gap × weeks × 7 / 30). It needs at least 3 such months; with fewer, the screen says there is no range yet.
- **Floor:** the existing company cash floor (Home targets, owner). When the low case (or the expected line without a range) dips under it, Home shows an amber alert naming the week, and the Monday digest names the week and lists the bills due in it.
- Read-only; nothing posts to the books.

## What-if (#314, board 34)

- **Current pace:** the average monthly revenue and expenses of the last three complete months, held flat for 36 months; cash today; the company cash floor; and, for the whole organization, existing loan payments as cash out (decision 0013: loans belong to the organization).
- **Levers** (at most 12): hire by title (count, monthly cost and added sales each, start month, ramp), change prices (percent of current sales), open a location or launch a business line (upfront cost, sales and costs ramping up, paid with cash, a loan or a mix: amount, rate, term), run a promotion (sales change and cost for some months), lose a client (monthly sales). Month 1 is next month.
- **Loans in a scenario:** a level monthly payment; interest is an expense, principal only cash.
- **Results:** cash for 36 months against the pace, profit for year 1 and 3 years, lowest cash and its month against the floor, interest paid, loan still owed, and "pays for itself": the first month from which cash stays at or above the pace.
- **Saved scenarios** (`scenario`, levers as JSON; at most 50 per company or organization) are compared against the current pace. Permission `scenario.plan` (Review kind): the owner and the finance controller, owner-only to change on the Roles screen. Audited: `scenario.save`, `scenario.delete`, `scenario.to_budget`.
- **Start a budget from it:** a draft for a place and year (needs `budget.draft` there): last year's actuals at the place, with revenue scaled up by the scenario's monthly profit gain or expenses by its loss, against the pace, in whole dollars. It still needs the owner's approval. Deleting the scenario leaves the budget.
- Scenarios never change the books.

## Regions and districts (#315, board 35)

- **Grouping nodes:** `region` and `district` are node kinds with no company and no money (the node table was rebuilt to allow them, migration 71; a CHECK keeps their company empty). A region sits under the organization; a district under a region or the organization. Owners and admins (`org.manage` at the organization) add, rename and remove them; a group is removed (archived) only when it has no locations, no districts and no access left. At most 200.
- **Membership:** a location joins at most one group, its nearest (`group_member`). Moving one needs `org.manage` and `access.grant` at the organization, because it changes who oversees the location; the owner is emailed when someone else does it. Only locations join. Groupings are current-only: a moved location brings its past figures with it, and the screen says so.
- **Access:** `access::ancestors` lists a grouped location's own chain first, then its group and the groups above. So oversee on Region North reaches its locations for Read and Review rights, and "exact" (operate) still means the place itself. Groups take oversee grants only, so nothing is posted, paid or approved through one. A group's overseer gets nothing at the companies, so company-wide books stay with the company's people. The matrix test has a row set for a finance controller overseeing a region.
- **Regional managers:** a custom role copied from Finance controller (oversee-only), given at the region.
- **Compare** (`compare_group`, Home, Oversight at `/oversight`, linked from Home's locations card): this month for each location in a group and the districts under it, or every location the caller reads: sales, sales against the approved budget, margin and labor as a share of sales, cash in the location's cash accounts, health and open items (open tasks at the location), with a total. Readers need `ledger.read` at the group. Health is the worse of Home's rule (margin against target, oldest overdue invoice) and the Budget vs actual margin-gap rule. Also shows who oversees the group and the location that most needs a look.
- Directives and reviews come next (#316, #317).

## Directives and correction requests (#316, board 36)

- **Who sends to whom:** the owner to anyone at a place below the organization; anyone else needs an oversee grant strictly above the place (a region over a location counts). The recipient must hold access at that exact place. Not to yourself. At most 200 open per sender. Refused sends are audited.
- **Kinds:** a directive (something to do) or a correction request, which must link the record to fix (`expense_claim:12`). A correction request grants nothing: the record's owner fixes it with the rights they have, and the overseer still can't edit it.
- **Flow:** it becomes a task for the recipient (due on its date) and a "Directives for you" line in their Monday digest. They answer or mark it done; the sender gets a task to close it. The sender or the owner closes it, which finishes every task about it. Closed ones stay listed for 90 days.
- **Late:** the hourly timer counts days late in the organization's time zone (a due date on a Saturday or Sunday counts from the Monday after). At 3 days it goes to the recipient's manager in the tree: a location manager at the place (unless the recipient is one), then whoever oversees its region or district and the groups above, then whoever oversees its company; never the recipient or the sender. At 7 days it goes to the owner. Each step once, as a task, audited `directive.escalate`. Answered ones stop.
- **Screen:** Home, Oversight, Directives (`/oversight?tab=directives`); tasks about a directive link there.
- **Data:** `directive` (migration 74). Text and answers are free text kept with the directive (data map: free text). Audited: `directive.send`, `directive.answer`, `directive.close`, `directive.escalate`.

## Periodic reviews (#317, board 36)

- **Checklist:** the owner sets how often (monthly, the default, or quarterly) and the items: system checks and reviewer items (1 to 20, one line each; each system check at most once). Default: the four system checks plus "Safety walk-through done" and "Over-budget lines explained". Audited `review.template`.
- **Opening:** the hourly timer opens this period's review (`2027-12` or `2027-Q4`) for each active location that has none, with its own copy of the checklist, due on the period's last day. A changed checklist or frequency leaves open reviews as they were. A location opened mid-period gets a review for that period.
- **System checks** (over the period so far, at the location): cash drawer closes within $5 and none waiting for review; submitted, approved or reimbursed expense claims all have a receipt; every bank account of the company signed off for the month before the period ends; every timesheet for weeks in the period approved. Each shows what it found. No data (no drawer, no bank account) passes and says so.
- **Reviewing:** anyone whose oversee access reaches the location ticks reviewer items (with a note) and writes notes; location managers and report readers can read it. Sign-off needs every reviewer item ticked, keeps the system results as found, locks the review and is audited `review.signoff` (with any failed checks). "Send a correction request" opens Directives.
- **Late:** not signed off 3 days after the due date (weekend due dates count from Monday), a task goes to the location's nearest overseer (its region or district, then its company); at 7 days to the owner. Each step once, audited `review.escalate`.
- **Screen:** Home, Oversight, Reviews (`/oversight?tab=reviews`). **Data:** migration 75 (`review_setting`, `review_check`, `review`, `review_item`). Notes are free text (data map).
