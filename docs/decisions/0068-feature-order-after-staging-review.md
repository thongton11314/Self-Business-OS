# 0068. Feature order after the 2026-12-16 staging review

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread: "Approve all" to the recommendation "start with moving people between locations, then Booking, and leave voice and the outside-assistant connector for later", and "fix the phone and tablet breakages and the consistency problems now, and polish later". Asked in #525.

## Decision

1. The review fixes and new features run side by side. The phone, tablet and consistency fixes from the [staging review](../design/staging-review-2026-12-16.md) (#507 to #519, #527, #528) go now; polish comes later.
2. The five planned features that weren't built go in this order:

| Order | Feature | Issue |
|---|---|---|
| 1 | Move people between locations and companies, with history | #524 |
| 2 | Booking calendar | #520 |
| Later | Rewards, packages and win-back offers (not ordered by the owner) | #521 |
| Later | Ask by voice | #523 |
| Later | Connector for the owner's own Claude or ChatGPT | #522 |

3. Each feature still starts with a mockup for the owner's approval before its code.

## Why

Moving people is something the owner does today by ending a job and adding a new one, which loses the link between the two and leaves access, timesheets and payroll to fix by hand. Booking is the next customer-facing gap. Voice and the outside connector are conveniences, and the connector opens a new outside access path.

## Rejected alternatives

- Fixes first, then features (#525 Q1 option A): the owner chose to do both now.
- Voice first (#525 Q2 recommendation): the owner moved it later.

## Consequences

- #524 starts with a mockup board on the streamlined experience canvas.
- Two questions from #525 were not answered and are copied onto their issues, to ask before those start: rewards mockups (#521) and how the outside connector signs in (#522, security posture, no default).
