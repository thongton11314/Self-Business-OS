# 0054. ICP plus a cloud service, as a future direction

- Status: Accepted as a direction; nothing is built now
- Approved: 2026-12-15 by the owner, in the project chat: "Thinking about for future scenario, what if the best hybrid for leveraging blockchain and cloud provider?" and, on the proposed split, "Yeah, is there any way that still build Dapp that have low cost?"

## Decision

If Business OS grows past one business per install, or adds heavy AI and reporting, it splits work this way:

| Side | Keeps |
|---|---|
| ICP (confidential subnet) | The records that must be trusted: money movements, approvals, clock-ins, role and ownership changes, the audit log. Every change still goes through the canister's guard |
| A cloud service | Volume and heavy lifting from a read copy: dashboards, reports and search, file and photo storage, email, AI features, analytics |

ICP sends each new record out as a signed event. The cloud keeps a read copy it can check against ICP and rebuild from it. If the cloud goes down or is tampered with, the records on ICP stay correct.

Until then, Business OS stays ICP-only and keeps costs low with the checklist in [icp-playbook.md](../icp-playbook.md#6-building-a-low-cost-dapp).

## Why

- Consensus is worth paying for on writes people must be able to trust; it isn't needed to draw a chart.
- For one business at today's size, ICP-only is simpler and cheap (a 500-person working day is ~$0.05 of cycles).

## Rejected alternatives

- Build the hybrid now: two systems to run and secure for no saving at today's size.
- Cloud only: loses tamper-proof records and the confidential subnet's memory privacy.

## Consequences

- Before building it: a new decision on the cloud provider, how the read copy meets the same privacy rules (encryption, who can read it), and what the signed event feed looks like.
- Selling to many businesses (#126) is the likely trigger to revisit this.
