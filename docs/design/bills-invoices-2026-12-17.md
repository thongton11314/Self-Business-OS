# Bills and invoices easier to follow, 2026-12-17

The owner found "Bills and invoices" hard to follow. Reviewed on `main` (`frontend/src/pages/BillsPage.tsx`, `frontend/src/bills/BillsTab.tsx`, `frontend/src/invoices/InvoicesTab.tsx`) and the 2026-12-16 staging screenshot. Approved the same day: [decision 0098](../decisions/0098-bills-and-invoices-easier-to-follow.md), [#705](https://github.com/thongton11314/Self-Business-OS/issues/705).

## What made it hard

- One page for two opposite flows, reached from Expenses › Bills and from Sales › Invoices.
- The bills tab stacks approvals, the vendor list and add form, Enter a bill, one list of every bill newest first, repeating bills and the aging table.
- No summary of what is late or due.
- A bill can't be opened; Record payment opens a small form under the table, dated today.
- The invoices tab starts with the client list; the status filter is a dropdown; a clicked invoice opens under the table.

## Mockups

| Board | What |
|---|---|
| [145](bills-invoices-2026-12-17/145-bills-to-pay.jpg) | Bills to pay |
| [146](bills-invoices-2026-12-17/146-open-and-pay.jpg) | Open a bill and pay it |
| [147](bills-invoices-2026-12-17/147-enter-a-bill.jpg) | Enter a bill |
| [148](bills-invoices-2026-12-17/148-invoices.jpg) | Invoices |
| [149](bills-invoices-2026-12-17/149-phone-and-what-changes.jpg) | Phone, and what changes and stays |

Names, businesses and amounts are made up.
