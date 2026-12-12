# 0013. Owner insights and growth tools: trends, run rate, ROI, loyalty and loans

- Status: Accepted (the loyalty row and the customer parts of the release split, meaning client tenure and lifetime revenue, retention by joining year, loyalty tiers and referral credits, are superseded by [0014](0014-b2c-customers.md))
- Approved: 2026-12-12 by the owner, on decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd3tPvYTC1BSdZhS26jRmcrp) (owner access only), for issue #23. Each answer is also recorded on #23. Amends [0002](0002-architecture.md) (core data model) and [0004](0004-functionality-and-releases.md) (data import).

## Decision

| Topic | Decision |
| --- | --- |
| Tags | Every transaction line carries two optional tags, **business line** and **program**, next to company and location. They fill in automatically (the client's usual line; any program whose dates and scope match). Staff see no extra field unless the admin turns it on. |
| Where the screens go | Home stays as it is plus an annual run-rate figure. Everything deeper sits under one **Insights** tab: Trends, Run rate and what-if, Programs and ROI, Clients and loyalty. |
| Release split | Release 1: tags; job titles, business lines and programs catalogs; trends over 1, 2 and 3 years with year-over-year compare; run-rate figures; ROI for locations and business lines; client tenure, lifetime revenue and at-risk flag. Release 2: what-if scenarios (moved from Later), promotions with discount rules and program ROI, retention by joining year, loyalty tiers and referral credits. |
| Past years | A summary-only import of monthly P&L totals per location, up to 3 years before go-live. Used for charts only and never posted to the books. Transaction import stays ruled out. |
| Loyalty | Loyalty measures for every client. Tiers with automatic invoice discounts exist but stay off until the owner turns them on. |
| Loans and growth plans | Only the owner adds and edits loans (balance, rate with dated changes, payment, end date, what it pays for) and each business line's planning growth and margin. What-if can plan a new business line paid for with cash, a loan or a mix, and shows cash, profit after interest, interest paid and payback against the current pace. Release 1: adding and editing loans, with repayments split into interest and principal in the books. Release 2: loan-funded growth plans in what-if, built on Plans. |

The full detail is in the design doc section "Insights and growth tools" and mockup boards 13 to 17.

## Why

The approved design answered "how are we doing this month, and where" but not ROI, multi-year growth, run-rate simulation, business lines, promotions or loyalty. Tagging lines from day one is cheap now and impossible to add to past data later. Keeping Home unchanged protects the owner's 10-second answer to cash, what needs them and location trouble.

## Rejected alternatives

- Staff pick the business line and program each time: more accurate but adds a tap to every entry.
- Putting all insights on Home in Release 1: busier Home and a longer Release 1.
- Starting trends empty at go-live: no useful history for up to 3 years.
- A full loyalty program on from the start: rewards that cost money before the owner chooses to offer them.

## Consequences

- Journal lines, invoices, time entries, expense claims and bills gain business line and program fields; running balances and the daily metrics table roll up by them.
- New Admin area "Business setup": job titles, business lines, programs, loans, past years.
- Scenarios never change the books; Business OS still never moves money or makes loan payments.
- Release 1 epics need sub-issues for these items once the mockups (#7) are approved.
