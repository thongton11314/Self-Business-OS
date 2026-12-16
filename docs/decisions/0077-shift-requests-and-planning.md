# 0077. Shift requests and planning: staff ask, swap and set availability; managers plan with checks and confirmations

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the shift request boards 97 to 101 so they can be built?", option "Approve as drawn"); recorded on #599
- Builds on work schedules (#461, [0059](0059-forgotten-punches.md)), Tasks approvals (#104) and phone notifications ([0064](0064-phone-notifications-web-push.md)). Amends [0016](0016-design-review-answers.md): shift swaps live on the Schedule tab that is already built and no longer wait for the booking calendar (#520).

## Decision

Mockups: boards 97 to 101 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/shift-requests-2026-12-16](../design/shift-requests-2026-12-16/).

| Board | Change | Build issue |
|---|---|---|
| 97 | People › Time › Schedule as a week grid: a row per person with availability, time off, open shifts, week hours, people on the floor against the usual need, closed days; a Requests panel to approve or send back; who has confirmed, with Remind; rules per place | #598 (grid, rules), #595 (requests panel) |
| 98 | Add a shift: for a person or as an open shift, several days, break, repeat weekly until a date, note; checks for availability, time off, other shifts, 40 hours and people on | #598 |
| 99 | My shifts on the phone: Confirm new shifts, the week, Your requests with who each waits on and a Remind button, open shifts to ask for | #595, #598 (Confirm) |
| 100 | Ask for a shift, Swap, Give away | #595, #596 |
| 101 | When I can work: hours per weekday, most hours a week, open-shift alerts, change from a date, approved by the manager | #597 |

Rules:

| Topic | Decision |
|---|---|
| Who approves | Anyone with `time.manage` at the place, or the owner. Never one's own request or a swap one is part of. |
| Remind | The requester can remind the approvers once every 12 hours. The approvers get an automatic reminder after 24 hours (default, per place), and the owner gets a task after 2 business days. The same Remind (every 12 hours) goes from planners to people who haven't confirmed. |
| Checks | Availability, time off, overlapping shifts, over 40 hours in a week, people on against the usual need. Warnings only, except an overlap, which is refused. |
| Requests close | 24 hours before the shift by default; a waiting request then expires and the person is told. |
| Place rules | Owners and Global Admins (`org.manage`) set per place: staff can ask for open shifts, staff can ask for any day and time, swaps need approval (default on), when requests close, when to remind the approver, a reminder to publish next week. |
| Money | Hours only on these screens; pay stays sealed. |

Build order: #595 (requests, Remind, timers) first, then #597 (availability) and #596 (swaps), then #598 (planner grid, repeats, confirmations, place rules). #598 can start alongside the others; it shows availability once #597 is in.

## Why

The owner asked for both directions: staff asking for work and the owner or admins assigning it. Homebase, 7shifts, Deputy and When I Work all pair a manager's week grid with staff availability, shift requests, swaps approved by a manager and confirmations, which matches the research in [hr-lifecycle-research-2026-12-16.md](../design/hr-lifecycle-research-2026-12-16.md). Using the Schedule tab and Tasks that are already built avoids waiting for the booking calendar, and the Waiting on chips and reminders reuse the approved joining and leaving patterns ([0075](0075-joining-and-leaving-progress.md)).

## Rejected alternatives

- Building shifts on the booking calendar first (0016's plan): delays a feature staff need now behind a larger one.
- Blocking shifts outside availability or over 40 hours: real weeks need exceptions; a warning and an approver are enough.
- Staff swapping without approval: payroll and coverage need a second person (as for time fixes in 0059).
- Showing labor cost in dollars on the planner: pay is sealed with vetKeys; hours are shown instead.

## Consequences

- New tables or columns in the organization canister (next free migration numbers): `shift_request`, `availability`, `schedule_rule`, and break, repeat, note and confirmation on `shift`.
- The hourly timer gains the request reminders; the cost is measured against the idle budget in each PR ([icp-playbook.md](../icp-playbook.md)).
- Ask tools read the same core functions as the screens ([0037](0037-ai-ready-and-easy-navigation.md)).
