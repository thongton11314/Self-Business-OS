# 0084. Bookkeeping made easy for owners

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the easy bookkeeping mockups, boards 121 to 128?", option "Approve all"); decision issue #635
- Builds on [0083](0083-second-person-only-when-there-is-one.md) (approved the same day) and the bank inbox, matching and reconciliation of #89. Approval limits, rules waiting for approval and the audit trail stay as they are.

## Decision

Owners handle money in plain words and the app writes the journals. Mockups: boards 121 to 128 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/easy-books-2026-12-16](../design/easy-books-2026-12-16/); assessment in [easy-books-2026-12-16.md](../design/easy-books-2026-12-16.md).

| Board | What | Build |
|---|---|---|
| 121 | Bank inbox: one sentence per line with the reason, Confirm or Change; Confirm sure matches (exact, one candidate only); Done by itself with Undo | #638 |
| 122 | Close matches within 5% or $100, whichever is smaller; the fee or difference booked in the same step; neighbouring Square days added up to one deposit; an optional rule for next time | #639 |
| 123, 124 | Record money: money out, money in and transfers in plain words, category names from the chart with the number beside them, receipt read by Ask, matched by itself when the bank line arrives; phone layout | #640 |
| 125 | Reconcile: tick list, live difference to $0.00, why it's off, changed since the last sign-off | #641 |
| 126 | Accounting opens on Start here; Accountant tools one click away; Bank's menu becomes Inbox, Record money, Reconcile, Accounts and feeds | #642 |
| 127 | Second person only when there is one ([0083](0083-second-person-only-when-there-is-one.md)) | #643 |
| 128 | What changes and stays, with the picks above | |

Money in and out entered on the plain forms gets the same check as a journal.

## Why

The 2026-12-16 assessment found bookkeeping friendly day to day but built for accountants once you touch the books: debit and credit entry, exact-only matching, a bare reconcile and 16 tabs. QuickBooks and Xero hide the accounting from owners behind plain forms, fee resolution, a live reconcile and an owner view. We can go further because we already know each Square day's fees and have the audit trail.

## Rejected alternatives

- Only relabel the Books screens: debits and credits would still be the only way to enter money.
- Separate owner and accountant apps: two places for one set of books.

## Consequences

- Each feature keeps one guarded core function for the screen, the endpoint and Ask ([0037](0037-ai-ready-and-easy-navigation.md)).
- Old links (`/books?tab=…`, `/bank?tab=…`) keep working.
- Order: #643 and #638 first, then #639 and #640, then #641 and #642.
