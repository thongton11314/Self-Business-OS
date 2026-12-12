# 0005. Brand, and no feature work before mockups are approved

- Status: Accepted. Mockups approved on 2026-12-12 ([0019](0019-release-1-mockups-approved.md)); the gate is open.
- Approved: 2026-12-11 by the owner ([design doc, "Mockups and brand"](../design/business-os-design.md#mockups-and-brand-approved-2026-12-12); [mockups canvas](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd))

## Decision

- **Name and look:** Business OS, simple B logo, teal accent, Inter typeface. Calm and data-dense, inspired by Stripe, with our own visual identity.
- **Themes:** light and dark, with a switch on every screen and in Profile.
- **Language switch:** English and Tiếng Việt under Profile and on sign-in, ready for when Vietnamese ships.
- **Gate:** feature development does not start until the owner approves the mockups. This is tracked by issue #7 "[Decision] Approve Release 1 mockups"; Release 1 area epics are blocked by it.

## Consequences

Before the gate opens, only scaffold, hosting, CI and project-management work may merge. When the owner approves, close #7, update this record's status line, and update [docs/STATUS.md](../STATUS.md).
