# 0054. The owner can be the second person on any company's bank inbox

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread: decision card "How should bank statements be matched when a company has one accountant?" (option "Owner can match any company's bank"), then "Go ahead to develop". Tracked in #435.

## Decision

- The owner's organization grant (Operate) gives `bank.operate` in every company below it, so the owner can upload statements and match, file, split, undo and write rules in any company's bank inbox.
- Matching or filing a line posts its own entries (a bill or invoice payment, a card deposit, a category). For the owner those posts are allowed only while that bank-inbox step runs (`access::bank_step`), the same idea as the owner's approved client credits (`ledger::post_approved_journal`). Outside a step the owner still oversees the books and has no `ledger.post` in a company.
- The two-person rule (#211) is unchanged: whoever imported a file can't file its lines, except the owner.

## Why

The real-world scenario (#430) showed that a company with one accountant could never clear an imported statement: the accountant can't file what they imported, and the owner's grant didn't reach the company's inbox. The code already intended the owner to be the second person.

## Rejected alternatives

- Finance controller may file lines someone else imported: needs a controller in every company.
- Keep it: every company would need two accountants.
- Give the owner `ledger.post` in every company: wider than asked; the owner would post subledger entries anywhere, not only from the bank inbox.

## Consequences

- Role matrix: owner (Operate) gains `bank.operate` at companies and locations.
- Staff, managers, HR, admins and CPAs are unchanged.
- The scenario goes back to one accountant per company when #430 and this land.
