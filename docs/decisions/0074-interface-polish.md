# 0074. Interface polish: what needs you first, filters every card follows, readable charts, one style

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the interface polish mockups, boards 80 to 88?", option "Approve, build it"); recorded on #572
- Updates the owner Home of board 7 (as built in #515) and the Plans page of [0070](0070-simpler-sales-and-plans-for-owners.md) (board 72). Their rules (permissions, approvals, limits; Plans never post to the books) stay.

## Decision

Nine changes from the 2026-12-16 UI review of staging. Mockups: boards 80 to 88 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/interface-polish-2026-12-16](../design/interface-polish-2026-12-16/).

| # | Board | Change | Build issue |
|---|---|---|---|
| 1 | 80, 81 | Home leads with Needs you (one button per line) and Alerts; Recent is a slim row of links | #573 |
| 2 | 80 | One filter bar (period, place) that every Home card follows; each card is tagged with what it shows | #573 |
| 3 | 82 | Charts: value labels, full names with room for values, a sentence answer, a message and next step instead of an empty chart, Show table, CSV and PNG in a ⋯ menu | #574 |
| 4 | 83 | Green, amber, red only when a place has sales and a target; otherwise a hollow dot that says why | #575 |
| 5 | 84 | Pages use the full width; the menu runs the whole height | #576 |
| 6 | 84, 85 | One style for buttons, dropdowns, file pickers (drop zone) and the top bar; disabled buttons say why | #576 |
| 7 | 86 | Tables: one ⋯ menu per row, statuses as colored chips with words | #577 |
| 8 | 87 | One company picker in the top bar, remembered on the device (covers #567) | #578 |
| 9 | 88 | Plans: one table of places in place of board 72's cards; same actions | #579 |

Build order: 1 to 4 first, then 5 to 9.

## Why

The owner asked for the interface to look nicer. The review found the answers owners come for (what needs me, is anything wrong) at the bottom of Home, cards that ignore the filters, charts with clipped or missing labels, green dots on places with $0, a narrow centred column, mixed controls, repeated row buttons, two company pickers and seven identical empty Plans cards.

## Rejected alternatives

- Restyle colors and fonts only: leaves the order, filter and empty-data problems.
- Keep board 72's cards for Plans: with 7 or more places the table is easier to scan.

## Consequences

- Frontend only: no Candid or data changes expected; same guarded endpoints.
- Shared components (Button, Select, FileDrop, StatusChip, RowActions, chart options) become the default for new screens.
- #567 is done by #578.
