# 0098. Bills and invoices easier to follow: two pages, tiles and a panel

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd1gQri8ryczGsLbLwWamce2) (decision card "Approve the Bills and invoices redesign, boards 145 to 149?", option "Approve all, build it"); questions in [#705](https://github.com/thongton11314/Self-Business-OS/issues/705)
- Asked for: 2026-12-17 by the owner: "Under Bill 'Bills and invoices', I quite not easy to follow. Maybe need better UI."
- Builds on [0074](0074-interface-polish.md) (board 86: row ⋯ menu and status chips, which stay) and [0067](0067-left-menu-grouped-by-the-work.md)

## Decision

Mockups: boards 145 to 149, images in [design/bills-invoices-2026-12-17](../design/bills-invoices-2026-12-17/); review in [bills-invoices-2026-12-17.md](../design/bills-invoices-2026-12-17.md).

| Board | Change | Build |
|---|---|---|
| 145 | Expenses › Bills is its own page, **Bills to pay**: tiles (Late, Next 7 days, Later, Paid this month) that filter; a Review line for approvals; chips, search, location filter; grouped by due date; tick several and pay; vendor aging as a By vendor view; Vendors and Repeating bills as buttons and their own pages | #711 |
| 146 | A bill opens in a side panel: path, lines, attachment, comments, payment with amount, date and account | #711 |
| 147 | Enter a bill: the bill first, new vendor inline, due date from terms, duplicate number warned before saving | #711 |
| 148 | Sales › Invoices is its own page with the same pattern; the invoice opens beside the list; clients move to Sales › Clients; client aging as a By client view | #712 |
| 149 | Phone layout; what changes and stays | #711, #712 |

Paying several bills saves one payment per bill. Frontend only: same guarded endpoints, roles, limits and approvals. Old links (`/bills?tab=invoices`, `/bills?bill=N`) keep working.

## Why

The page mixed money out and money in, put the vendor and client lists above the work, listed every bill newest first with no summary, and gave no way to open a bill; the payment form opened under a long table.

## Rejected alternatives

- Keep one page with tabs and only tidy it: the menu already treats bills and invoices as separate, and the mix was the main confusion.

## Consequences

- No Candid or data changes.
- The Ask fill on Enter a bill uses what Record money (#640) already reads; if it isn't available for bills, the drop zone attaches the file and the fill is a follow-up.
