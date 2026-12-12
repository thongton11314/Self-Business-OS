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
| Periods | Period is the YYYYMM of the entry date. Closing periods, and refusing posts into closed ones, comes with #95. |
| Who | Accountants draft, submit, post and approve at their company; controllers approve (oversee); owner everything; CPA reads. Every step is audited. |
