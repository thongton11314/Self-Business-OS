# Ledger: how the design is applied

How the books core (issue #68) reads the design doc's "Books" module, decisions 0002 and 0003, and review item S4. Small choices made while building are listed here so the owner can overturn them.

| Topic | What the code does |
|---|---|
| Amounts | Integer cents everywhere; no floating point. A line has a debit or a credit, never both. A journal has 2 to 500 lines and must balance to the cent. |
| Chart of accounts | Each new company gets the US small-business template (53 accounts, `core/src/chart.rs`). Accounts can be added and archived, never deleted; an archived account takes no new lines. |
| States | draft → submitted → posted, or submitted → escalated (over the approver's limit) → posted, or → rejected (sent back with a note). A rejected journal stays as a record; the maker enters a corrected one as a new journal. Review notes are at most 500 characters. |
| Four eyes | The maker can never approve their own journal (denied and audited). Each person approves a journal once. |
| Approval limits | Accountant $5,000, controller $25,000, owner no limit by default (design "Suggested approval limits"); the owner can change them per company (#75, `bos_core::limits`). An approver's limit is the highest of the roles they hold at that company. Within the limit the journal posts on that approval; over it, it escalates to the next level. |
| Verified amounts | Approval cards fetch the journal with the `journal_for_review` update call (consensus, review S3) and pass the total they showed to `approve_journal`; if the total changed, the approval is refused. |
| Posting | Balances update in the same call: `balance` per (company, period, location, account), and a separate sparse `tag_balance` for business lines and programs (S4). Reports read balances, never journal lines (benchmarked in #38). |
| Send-backs | Every approval, escalation and send-back is kept with its note and returned with the journal, so the maker sees why it came back. |
| Archived companies | History stays readable; no new accounts, journals, submissions, approvals or reversals until the company is restored. |
| Upgrades | Companies that existed before the ledger get the template chart when migration 4 runs. |
| Corrections | Reversal only: `reverse_journal` creates a submitted journal with the sides swapped that goes through normal approval. Both stay visible and linked; a journal is reversed at most once. Posted lines can't change, be added to or be moved into (database triggers). |
| Paging | Journals are paged newest first by id (keyset, `before_id`). A page stops at 5,000 lines or about 1 MB of estimated reply, whichever comes first, so replies stay well under 2 MiB. Line memos are at most 200 characters and journal memos 500. |
| Periods | Period is the YYYYMM of the entry date. Closing and reopening are in "Periods and close" below (#95). |
| Who | Accountants draft, submit, post and approve at their company; controllers approve (oversee); owner everything; CPA reads. Every step is audited. |

## Periods and close (#95)

How `bos_core::period` reads the design doc's "Month-end close" and module 10. Choices the owner can overturn are marked *choice*.

| Topic | What the code does |
|---|---|
| States | A company's month is open, soft closed or hard closed. A month with no record is open. |
| Soft close | The accountant (`period.close`) soft closes once every active office and location has its three checklist items ticked (drawers closed, bank reconciled, documents approved) and no journal in the month waits for approval. A soft-closed month takes only the accountant's manual and opening entries; journals from imports, bills, claims and other sources are refused (*choice*). The accountant can take back a soft close without the owner (*choice*: the owner-only rule applies to locked months). |
| Checklist | Ticked by hand in Release 1, each tick audited with who and when. "Not needed" needs a note (a location with no drawer). The items become automatic as the drawer, bank and document modules land; until then the accountant ticks them (*choice*). |
| Hard close | A controller or the owner (`period.signoff`), never the person who soft closed it (four eyes, *choice*). Every earlier month with activity must be hard closed first, so a closed balance sheet can't move (*choice*). Nothing posts into a hard-closed month: creating, submitting, approving or reversing a journal dated in it is denied and audited. The check runs again at posting, so a journal waiting when the month closed can't slip in. |
| Reopen | Only for hard-closed months. The accountant asks with a reason; the owner (`period.reopen`, owner role only) approves or declines; the owner's own request is approved at once. An approved reopen takes effect 24 hours later and the owner can cancel it until then (0003 #9, like Admin grants). The owner gets an email for each request and approval. Closing the month again later wins over the old reopen. |
| Opening balances | One journal per company with source `opening`, dated the day before the books start, entered by the accountant. It must balance (refused otherwise) and goes through the normal approval. A company has one; to change it, reverse it and enter a new one. The screen can import them from a trial balance file. |
| Journal sources | Other modules create journals with `ledger::create_journal_with_source` and a short source name (`bank_import`, `bill`, ...). The month's status decides whether that source may post. |
| System postings | Daily point-of-sale sales (`pos_sale`, #90) are posted by the system through `ledger::post_system_journal`, which only the system actor may call and which skips approval: there is no human maker to check, and the control is the expected deposit matched in the bank inbox (#89). The month check still applies; a sales day in a closed month books on the first day of the next open month ([money-in-notes.md](money-in-notes.md#square-sales-and-daily-posting-90)). |

## Books screens (#96)

| Topic | What the screen does |
|---|---|
| Tabs | Accounts, New entry, Journals, Trial balance, General ledger, Periods, Opening balances; Alt+1 to Alt+7 switch. The company is the scope's company, or a picker when several are visible. |
| Journal entry | Save stays off until debits equal credits and every line has an account and a location; the difference shows as you type. ⌘/Ctrl+Enter saves and submits, Alt+L adds a line. Archived accounts aren't offered. |
| Approvals | Until Tasks (#104) ships, approvers approve or send back from the Journals tab. The amount is re-read through consensus (`journal_for_review`) before approving (0003 #13). |
| General ledger | `general_ledger` returns posted lines newest first, 200 a page, by account and location; the trial balance links each account to its ledger lines. |
| Who sees what | Buttons follow the roles at the current scope; the canister checks every call regardless. |

## Subledger postings (#86)

Invoices post at once through `ledger::post_subledger_journal` (needs `ledger.post`; sources `invoice`, `invoice_payment`, `invoice_credit`): the document carries its own controls, so there is no second approver. An owner-approved credit over $500 posts through `ledger::post_approved_journal`, crate-only, which skips the posting capability after the caller checked `invoice.credit_approve`. Both go through `insert_journal`, so closed months refuse them. See [invoices-notes.md](invoices-notes.md).

## Intercompany entries (#297)

| Topic | Rule |
|---|---|
| Shape | Two journals, one per company, each balanced on its own, linked by `partner_journal_id` (migration 62). Source `intercompany`, which a soft-closed month takes like manual entries |
| Due accounts | The company that paid or lent debits 1400 Due from related companies; the other credits 2450 Due to related companies. The net through 1400 and 2450 in one half must offset the other exactly, and neither may be zero. Both codes sit outside the 1500 fixed-asset and 2500 loan ranges, so cash flow (operating) and ROI are unaffected |
| Access | Drafting needs `ledger.draft` in both companies; approving needs `ledger.approve` in both. The maker can't approve either half |
| Approval | Approving either half approves both. Each company's limit must cover its own half; if either is over, both escalate |
| Send back and reverse | Sending back one half sends back both. Reversing one starts a reversal of both, linked as a new pair and approved together. Payroll's automatic reversal refuses an intercompany half |
| Screen | Books, Between companies (mockup board 27): pick what happened (shared cost or loan), the two companies, amount, the account and location in each; the preview shows both entries. Journals list "(between companies, with #N)" |

