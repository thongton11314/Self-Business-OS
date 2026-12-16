# Easy bookkeeping for owners, 2026-12-16

The owner asked how friendly bookkeeping is in the app, how other products handle it, and for mockups of what we'd do better. This checks `main` at `881b872`, which is ahead of staging. The interface polish (#581) and Needs you (#610) are on `main`, but the five findings below are not fixed there. No open PR touches Books or Bank (checked #604, #616, #619, #621, #629, #634).

## Verdict

Day to day it's friendly, because most entries make themselves: Square days post with their fees, bank feeds bring lines three times a day, repeating bills fill in, rules file lines and suggest new rules. Once you touch the books directly it's built for an accountant. About 7 out of 10 for an owner with a bookkeeper, 4 out of 10 for one doing it alone.

## Findings on main

| # | Finding | Where on main | How others do it |
|---|---|---|---|
| 1 | The only way to enter money by hand is New entry, with Debit and Credit columns and accounting names | `BooksPage.tsx`, `books.debit` / `books.credit` | QuickBooks: Expense, Check, Deposit forms; journals are a last resort. Xero, Wave: Spend and Receive money |
| 2 | Bank suggestions are exact amounts only ("Nothing with this exact amount"); a short deposit has to be split by hand. Square fees already post with each day, so a single-day Square deposit matches; the gaps are deposits that cover several days, other processors' fees, and small differences | `BankMatch.tsx`; [money-in-notes](money-in-notes.md) Suggestions | QuickBooks: Resolve the difference to Bank fees. Xero: Find & Match with a Bank fee or Minor adjustment |
| 3 | A second person must approve journals, rules, imported lines and reconciliations, which a solo owner can't get | [ledger-notes](ledger-notes.md) Four eyes; [0028](../decisions/0028-security-review-follow-ups.md) | Approval workflows are off by default: QuickBooks Advanced (bills), Xero via ApprovalMax. **Decided: [0083](../decisions/0083-second-person-only-when-there-is-one.md)** |
| 4 | Reconcile takes a statement balance and gives a status, with no tick list or difference | `BankReconcile.tsx` (board 84 layout) | QuickBooks: cleared list with a live difference to $0.00, and a discrepancy report since the last reconciliation |
| 5 | Books has 9 tabs and Bank has 7, with no place for an owner to start | `BooksPage.tsx` `TABS`, `BankPage.tsx` | QuickBooks: Business view and Accountant view |

## Mockups

Boards 121 to 128 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt), styled from the current UI on `main`. The owner approved them all on 2026-12-16 ([0083](../decisions/0083-second-person-only-when-there-is-one.md) for board 127, [0084](../decisions/0084-easy-bookkeeping-for-owners.md) for the rest); build issues #638 to #643.

| Board | What |
|---|---|
| 121 | Bank inbox: one sentence per line with the reason, Confirm or Change; Confirm sure matches; Done by itself with undo |
| 122 | A close line: book a known fee or a difference in one step; several Square days add up to one deposit |
| 123 | Record money: money out, in and between accounts in plain words, with what it records shown below |
| 124 | Money out on a phone: snap the receipt, check, save |
| 125 | Reconcile: tick list, live difference, why it's off, changed since the last sign-off |
| 126 | Accounting opens on Start here; Accountant tools one click away; Bank's 7 tabs become 4 |
| 127 | Settings › Approvals: a second person only when there is one (approved) |
| 128 | What changes, what stays, and my picks |

![Inbox](easy-books-2026-12-16/121-inbox.jpg)
![Close match](easy-books-2026-12-16/122-close-match.jpg)
![Record money](easy-books-2026-12-16/123-record-money.jpg)
![Money out on a phone](easy-books-2026-12-16/124-money-out-phone.jpg)
![Reconcile](easy-books-2026-12-16/125-reconcile.jpg)
![Accounting start here](easy-books-2026-12-16/126-accounting-start-here.jpg)
![Approval by size](easy-books-2026-12-16/127-approval-by-size.jpg)
![What changes](easy-books-2026-12-16/128-what-changes.jpg)

Sources: [QuickBooks fees when matching](https://quickbooks.intuit.com/learn-support/en-us/banking/how-to-account-for-bank-fees-when-matching-transactions-in-bank/00/262597), [QuickBooks journal entries](https://quickbooks.intuit.com/learn-support/en-global/help-article/accounting-bookkeeping/create-journal-entry-quickbooks-online/L6Bzy9mT9_ROW_en), [QuickBooks bill approvals](https://quickbooks.intuit.com/learn-support/en-us/help-article/manage-workflows/set-use-bill-approval-payment-release-workflows/L1IOLL9hv_US_en_US), [QuickBooks reconcile fixes](https://quickbooks.intuit.com/learn-support/en-ca/help-article/alerts-notifications/fix-issues-accounts-reconciled-past-quickbooks/L2NyvXpxl_CA_en_CA), [Xero adjustments idea](https://productideas.xero.com/forums/967136-banking-chart-of-accounts/suggestions/47297030-bank-reconciliation-find-and-match-transactions).
