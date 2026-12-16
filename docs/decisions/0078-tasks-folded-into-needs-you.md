# 0078. Tasks folded into Home's Needs you

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve folding Tasks into Home's Needs you, boards 102 to 106?", option "Approve, fold for everyone"); build issue #607
- Updates the menus of [0016](0016-design-review-answers.md) and the Tasks screen (board 44, #104). Approval rules, limits, roles and audit stay as they are.

## Decision

Tasks stops being its own screen and menu item. Its list becomes Home's **Needs you**, one list in one place for owners and managers. Mockups: boards 102 to 106 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/needs-you-2026-12-16](../design/needs-you-2026-12-16/).

| Board | What |
|---|---|
| 102 | Owner Home: Needs you grouped by kind (Approvals, Requests, Joining and leaving, Reminders) with filter chips, Approve and Send back on the row, "Late" after 2 business days |
| 103 | Owner phone: Home carries the count; Tasks leaves the bar and Time takes its slot |
| 104 | Home › Needs you (`/home/needs-you`): the full list for anyone with many approvals, with kind and place filters, oldest first, and bulk approve for rows that pass every check |
| 105 | Manager phone: Needs you with its count takes Tasks' slot in the bar |
| 106 | Menus before and after, and where each kind of item lands |

- The Home menu group gets **Overview** and **Needs you** (with the count) for every role that had Tasks.
- Shift requests, open shifts, swaps and give-aways ([0077](0077-shift-requests-and-planning.md)) land under Requests; joining and leaving steps ([0075](0075-joining-and-leaving-progress.md)) land under Joining and leaving when the next step waits on the viewer.
- `/tasks` keeps working and opens Home › Needs you with the same filter, so emails, notifications, pins and Ask answers still land.
- Staff's own requests stay on Today and My shifts.

## Why

Home's Needs you card (board 80) already showed the same items as Tasks, so a small shop had two places for one list. Owners come to Home first; managers with many approvals still get a full page, as a view of the same list rather than a separate screen.

## Rejected alternatives

- Fold for owners only and keep Tasks for managers: two names for one list.
- Keep Tasks as it is: Home and Tasks keep repeating each other.

## Consequences

- Frontend change: no new endpoints or data. Bulk approve calls the same per-item endpoint, so each approval is checked and logged on its own.
- Menu tests and the phone bars change for owner and manager roles.
