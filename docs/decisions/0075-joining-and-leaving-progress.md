# 0075. Joining and leaving: progress for every hire and leaver, owners and due dates, held items, licenses, documents and dated pay changes

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the joining and leaving mockups, boards 89 to 96?", option "Approve as drawn"); recorded on #585
- Builds on hiring, onboarding and offboarding (#77, [hiring-notes.md](../design/hiring-notes.md)). Their rules (who requests, approves and records a last day; access from local midnight; nothing deleted) stay.

## Decision

Mockups: boards 89 to 96 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/joining-and-leaving-2026-12-16](../design/joining-and-leaving-2026-12-16/).

| Board | Change | Build issue |
|---|---|---|
| 89 | People › Joining and leaving: everyone joining or leaving, a progress bar per person, the next step and who it waits on, status chips (Waiting on, Needs review, Stuck, On track, Needs you) | #590 |
| 90 | One person joining: system steps tick themselves (hire approved, invite sent with its expiry, signed in, email confirmed, access starts, first clock-in ends onboarding) beside checklist items | #590, #591 |
| 91 | One person leaving: last day, invites cancelled, shifts after the last day removed, access ends on a date, roles left for the owner, one row per held item (Returned, Not returned, Write off), last timesheet, final pay with the state's rule, exit notes, record kept; End access now | #590, #591, #586 |
| 90, 91 | Every item has an owner and a due date counted from the start date or last day; late items go red and into Tasks; Needs review; skip with a reason; checklist templates per job title | #591 |
| 92 | The new hire's own page on a phone before day one | #592 |
| 93 | What each person holds (keys, cards, equipment, drawer custody, uniforms) on their profile | #586 |
| 94 | Licenses and expiry reminders | #587 |
| 95 | Documents to sign on the phone before day one | #588 |
| 96 | Pay and job changes with an effective date | #589 |

Owner answers on the two rules the boards raised:

- An expired license **warns when scheduling only**; it doesn't block clock-in.
- Raises **inside the job title's pay range stay with HR**; only pay outside the range goes to the owner (as #77). No extra percentage rule.

Build order: #590 first (it reads today's data), then #591 and #586, then #592, #587, #588, #589.

## Why

The owner asked whether admins can see onboarding and offboarding as a pipeline: setup steps ticked green, waiting for email confirmation, and so on. The app already ran most steps in the background but showed only two plain checklists, so nobody could tell who was stuck or on whom. Research on Gusto, Rippling, BambooHR, 7shifts, Personio and Workday ([hr-lifecycle-research-2026-12-16.md](../design/hr-lifecycle-research-2026-12-16.md)) showed the same patterns: one list of everyone in flight, automatic steps, owners and due dates, review states, templates by job, and offboarding as one dated action that cascades.

## Rejected alternatives

- Keep the checklists and add colors only: still no cross-person view and no "waiting on".
- Block clock-in on an expired license: can leave a shift uncovered without warning; can be tightened later.
- Send raises over 15% to the owner even inside the range: the owner chose to keep the range as the only limit.

## Consequences

- New core function `joining_leaving_progress` used by the page, an endpoint and an Ask tool (0037).
- New migrations for task owners, due dates, states and templates (#591), holds (#586), licenses (#587), documents (#588) and dated pay changes (#589).
- Recording a last day now also removes the person's later shifts and gives the manager a task to cover them.
