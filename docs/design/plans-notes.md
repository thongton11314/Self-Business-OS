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
