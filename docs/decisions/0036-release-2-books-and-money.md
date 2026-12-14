# 0036. Release 2 books and money: mockups and rules

- Status: Accepted
- Approved: 2026-12-14 by the owner, on the "Approve the Release 2 books and money mockups" card in the project thread (option "Approve as drawn"), recorded in [#306](https://github.com/thongton11314/Self-Business-OS/issues/306)

## Decision

The owner approved mockup boards 26 to 30 ([Release 2 books and money mockups](https://claude.ai/artifact/NE2zstg9QJMqn6p44JhUQa)) as drawn, with these rules:

| Feature | Issue | Board | Rules |
|---|---|---|---|
| Intercompany entries | #297 | 27 | One journal in each company, tied together. Each half balances in its own company; what one company is owed on 1400 Due from related companies equals what the other owes on 2450 Due to related companies. Submitted, approved, sent back and reversed as one. The approver needs journal approval in both companies, and each company's limit must cover its own half. A closed month in either company blocks it |
| Transfers between accounts and companies | #296 | 26 | Money out and the same amount in within 5 days is suggested as a transfer; a person confirms. Between companies it becomes an intercompany entry. A one-sided transfer goes to 1095 Transfers in transit |
| Combined report eliminations | #298 | 28 | At organization scope, an Eliminations column takes out Due from and Due to related companies and intercompany revenue and expense; a mismatch is shown, not hidden |
| Repeating bills | #299 | 29 | Weekly, monthly, quarterly or yearly; each bill is a draft sent for approval with a task to the accountant; never posted or paid alone |
| Retainer invoices | #301 | 29 | A monthly draft invoice and a task; never sent alone |
| Check register | #302 | 30 | Recording a check posts the payment; a matching bank line clears it without posting again; voiding reverses; numbers can't repeat on one account; stale after 180 days |
| Suggested bank rules | #303 | 30 | After 3 identical filings in 90 days; accepting creates a rule that waits for approval; dismissing is permanent |

New template accounts, added to every company that doesn't already use the code: 1095 Transfers in transit (cash), 1400 Due from related companies, 2450 Due to related companies.

## Why

The design doc lists these as Release 2 books and money items (§7 Invoices, §8 Bills, §9 Bank, §10 Books, §11 Reports). The codes 1500 and 2500 first proposed for intercompany balances were already used for equipment and current loans, which drive the cash flow sections and ROI, so 1400 and 2450 were chosen to stay operating. Nothing posts, pays or sends without a person, in line with 0016 (no auto-approval).

## Rejected alternatives

- One journal spanning two companies: each company's books must balance on their own, and closing, reporting and the CPA package are per company.
- Approving each half separately: one half could post without the other and the companies would disagree.
- Posting repeating bills or sending retainer invoices automatically: ruled out by 0016.

## Consequences

- `journal.partner_journal_id` ties the halves (migration 62). Subledgers that reverse journals on their own refuse an intercompany half.
- "intercompany" is a journal source a soft-closed month still takes, like the accountant's manual entries.
- Builds follow the order #297, #296, #298, #302, #299, #301, #303, one PR each.
