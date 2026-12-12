# 0019. Release 1 mockups approved; feature development starts

- Status: Accepted
- Approved: 2026-12-12 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdPktnMsFSSZ5DoXpXBPrXV1) (owner access only): "Mockup approved, performance approve, security approved." Closes issue #7. Opens the gate set by [0005](0005-brand-and-mockups-gate.md).

## Decision

| Topic | Decision |
| --- | --- |
| Mockups | The [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) (boards 1 to 23, including the changes from 0013 to 0016) are the approved design reference for Release 1 screens. |
| Feature work | Release 1 feature work may start. Epics #8 Books, #9 Expenses, #10 Time and #11 Documents are no longer blocked by #7. |
| Performance and security | The owner approved the pre-production review's performance plan and the security plan on the same day. The fixes stay tracked under epic #31. |
| Within a screen | Claude may make small layout choices inside an approved board and lists them under "Choices I made" in the PR. A new screen, a removed screen or a changed flow goes back to the owner. |

## Why

Mockups were the last gate before building (0005). The owner reviewed them after the design review (0016) and the pre-production review (0017).

## Rejected alternatives

None: this record closes a gate that was always planned.

## Consequences

- Each Release 1 epic is broken into sub-issues with full metadata before code starts (CLAUDE.md "Filing an issue").
- The test harness items from the pre-production review (#36 upgrade and Candid tests, #38 benchmarks) land before or with the first ledger code.
- Design doc "Mockups and brand" now reads approved.
