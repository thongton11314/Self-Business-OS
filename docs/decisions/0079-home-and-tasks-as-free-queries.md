# 0079. Home and Tasks load as free queries; approvals check what was shown

- Status: Accepted
- Approved: 2026-12-16 by the owner, on the decision card "Switch Home and Tasks to free calls, with amounts checked at approval?" ("Yes, Home and Tasks as free calls") in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd6MZX6S1fmHK4fYB8yEFgXj)

## Decision

- The app reads Home and the Tasks inbox with two new query methods, `home_view` and `task_inbox`: free, and about 0.2 s instead of 1 to 2 s. The screens look and behave the same.
- Approving from Tasks sends `shown`, the card's text as the person saw it (it carries the amount), to `decide_task`. The canister re-reads its own copy and refuses the approval if the two differ ("this changed since you opened it"). Sending back needs no match: it moves no money.
- The update methods `home` and `tasks` stay, unused by the app, so the Candid interface stays backward compatible.
- Everything else stays an update: approval lists on their own screens (`claims_to_review`, `timesheets_to_approve`, `list_bills`, `journal_for_review`), pay and contact reads, and downloads, because they show amounts people approve on or must be logged.

## Why

- Reports, Books, Sales and the map were already queries; Home and Tasks were the only screens paid on every load, including each return to the app's tab. They were about a quarter of what people's calls cost in the 500-person load test (Tasks ~16M cycles a load, Home ~35M).
- The saving is modest, roughly 10 to 20% of everyday running cost and well under $1 a month for one business; the speed is the bigger gain.
- Decision 0003 #13 (threat 7) asks that amounts people approve on are verified. A faulty replica could show a wrong number on Home or a Tasks card, but it can't get a wrong amount approved: the approval is an update, through consensus, and it checks the amount shown.

## Rejected alternatives

- Certified data for Home and Tasks: a Merkle tree over SQLite results, months of work for cents.
- Turning `home` and `tasks` themselves into queries: a Candid break (a method's mode can't change), which needs a staging allowance (0040) and leaves production to take the same break.
- A one-minute background refresh while the screen is open: offered, not chosen. Screens still reload on open, on return to the tab and after the person's own change.

## Consequences

- Refines [0003](0003-security-by-design.md) #13: a plain query may show an approvable amount when the approval itself re-checks it by update. New approval kinds in the Tasks inbox put their amount in the card text so the check covers it.
- `home` and `tasks` can be removed in a later, owner-approved Candid break.
- [icp-playbook.md](../icp-playbook.md) section 3 states the rule.
