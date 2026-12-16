# 0069. Simpler Sales and Plans for owners: answers first, one button per card

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the simpler Sales and Plans boards 70 to 72?", option "Approve, build it"); recorded on #539
- Updates the Sales screen of [0014](0014-b2c-customers.md) (board 18) and the Plans screens of [0035](0035-release-2-plans-oversight-mockups.md) (boards 31 to 34). Their rules (approvals, locks, limits, Plans never post to the books) stay.

## Decision

Owners are not accountants, and the businesses mostly sell to walk-in customers (B2C, 0014). Sales and Plans lead with the answer and give each card one main button. Mockups: boards 70 to 72 on the [simpler Sales and Plans canvas](https://claude.ai/artifact/DNy8np6Pbx6DL9vxtqasRV).

| Screen | Before | Now |
|---|---|---|
| Sales › Today (boards 70, 71) | Date box, up to 5 tabs, 6 tiles, a 9-column table | One sentence ("Yesterday you sold $8,420, up 12% on last Tuesday"), period chips (Today, Yesterday, This week, This month), 3 numbers (Sales, Customers, Coming to your bank), Needs you with one button per line, places with tax, tips, fees and refunds under Details, What sold by business line |
| Point of sale setup and file import | Sales tabs | Settings › Integrations (set once); `/sales?tab=setup` and `?tab=import` go there |
| Insights › Plans (board 72) | 4 tabs, each with its own picker, versions list and a 12-month grid | One page: cash for 13 weeks against the floor in one sentence, one card per place with its status and one button (Start from last year with a growth chip, Approve or Send back, See what's over), Try a change with the six what-if levers as plain chips; the grid and versions stay under Edit details |

Comparisons: a day against the same weekday last week, a week against the same days last week, a month against the same dates last year. Needs you shows Square read errors, drawers left without a count or waiting for review, and refunds at a place over three times the comparison (or $100 when it had none).

A new query `list_sales_range(from, to, unit)` adds a place's days up over at most 92 days, through the same read guard as `list_sales_days`.

## Why

The owner asked for "fewer buttons but more impact" for non-technical owners, and confirmed the app is mainly B2C. Square, Toast and Shopify POS dashboards open the same way: the day's sales against a comparison, a few numbers, then exceptions.

## Rejected alternatives

- Keep the tabs and only restyle: the owner still has to know which tab answers which question.
- Hold: the screens stay accountant-shaped.

## Consequences

- Sales: #540. Plans: #541. Customers stays reachable from Sales (its own menu line under 0067).
- No data changes; the one Candid addition is backward compatible.
