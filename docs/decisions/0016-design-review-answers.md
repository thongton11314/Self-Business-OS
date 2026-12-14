# 0016. Design review answers: role menus, win-back offers, shifts, sales tax, approvals

- Status: Accepted. The desktop menus are regrouped by [0044](0044-streamlined-menus-approvals-ask-profile-timeline.md); the phone bars stand
- Approved: 2026-12-12 by the owner, on decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd8m64k7PeJaeZZpQ1dd1LYX) (owner access only), for issue #29. Each answer matched the recommendation. Amends [0004](0004-functionality-and-releases.md) (sales tax report in Release 1; shift schedules in Release 2) and [0015](0015-ai-assistant.md) (schedule-change drafts move to Release 2 with shifts).

## Decision

| Topic | Decision |
| --- | --- |
| Navigation | Menus are shaped by role. Owner and managers on desktop: Home, Insights, Locations, Sales, Booking, Tasks, Reports, Admin. The accountant adds Bank, Books, and Bills and invoices. Phone: owner and managers get Home, Tasks, Ask, Reports, More; staff get Time, Expenses, Ask, Tasks, Me. Approvals live in Tasks. ⌘K opens Ask. |
| Win-back offers | Release 2, with rewards and booking reminders. Release 1 shows at-risk customers, and managers can export the list. All customer messaging, consent and opt-out ship together. |
| Shift schedules | Release 2, built on the booking calendar: each staff member's calendar also holds their shifts, and the manager approves swaps. Release 1 has no shift schedules; the assistant's schedule-change drafts (0015) arrive with them in Release 2. |
| Sales tax report | Release 1: sales tax collected by state and location, built from point-of-sale data (Square and file imports), in Reports and the CPA package. Filing stays with the CPA. |
| Small expense claims | No automatic approval. The manager approves every claim, as the approved four-eyes rule says. |
| Large invoices | No owner approval to send an invoice. The approved limits stand: credits and write-offs over $500 go to the owner. |

## Why

The full design review (#29, [review notes](../design/review-2026-12-12.md)) found ideas on the mockups that the approved design didn't cover. Role-shaped menus match the approved role-shaped home screens. Moving messaging and shifts to Release 2 keeps Release 1 smaller and reuses the booking calendar. Sales tax comes in with every imported sale, so the report is cheap and completes the CPA package. Keeping manager approval and the approved limits leaves the security controls unchanged.

## Rejected alternatives

- One menu for everyone: more screens to wade through for each person.
- Win-back emails in Release 1: messaging and consent would be split across two releases.
- Basic shifts in Release 1, or no shifts at all: a bigger Release 1, or a gap staff would feel.
- Using Square's own sales tax report: the CPA would need a second source.
- Auto-approving claims under a limit: weakens maker-checker.
- Owner approval for invoices over $10,000: invoices are rare now, and credits are already covered.

## Consequences

- Release 1 epics gain a sales tax report sub-issue (Books or Reports) once #7 is approved.
- Release 2 gains shift schedules (with booking) and win-back offers (with rewards).
- The mockups already show every answer; boards 1, 3, 5, 9, 10, 16, 22 and 23 carry them.
