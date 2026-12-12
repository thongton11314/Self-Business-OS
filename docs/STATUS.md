# Status

Last updated: 2026-12-12. Update this file in the same PR whenever something here changes. Live work is on the [project board](https://github.com/users/thongton11314/projects/15).

## Phase

Foundations are done and staging is live. **Waiting on the owner to approve the Release 1 mockups** (#7). No feature work starts before that ([0005](decisions/0005-brand-and-mockups-gate.md)).

## Done

| Date | What | Where |
|---|---|---|
| 2026-12-11 | Architecture, security and functionality approved | [decisions](decisions/README.md) |
| 2026-12-11 | Repo scaffold, CI/CD, reproducible builds, hosting runbook | #1, #2 |
| 2026-12-12 | Staging live on the confidential subnet, auto-deploys from `main` | #3, #4, #5; https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io |
| 2026-12-12 | Project management: board, labels, milestones, issue forms, metadata checks, decision records | #14 |
| 2026-12-12 | Board automation workflow (`Project board`, uses the `GH_PROJECT_KEY` secret) | #20 |
| 2026-12-12 | Owner insights and growth tools designed and added to the mockups (boards 13 to 17) | #23, [0013](decisions/0013-owner-insights-and-growth.md) |
| 2026-12-12 | Customer side redesigned for B2C (Square point of sale, booking, rewards, privacy, cash drawers, cash or split pay); mockup boards 16, 18 to 21 | #25, [0014](decisions/0014-b2c-customers.md) |
| 2026-12-12 | AI assistant designed (ask, open the screen, draft; Claude with personal details removed; everyone in Release 1; outside-assistant connector in Release 2); mockup boards 22 and 23 | #27, [0015](decisions/0015-ai-assistant.md) |
| 2026-12-12 | Full design review: mockups, design doc and decisions checked against each other; numbers, names, roles, releases and links made consistent | #29, [mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) |

## In progress

| What | Issue | Notes |
|---|---|---|
| Owner review of Release 1 mockups | #7 | [Mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) |
| Owner answers on six design-review questions (navigation, win-back offers, shift schedules, sales tax report, auto-approved expenses, invoice approval) | #29 | Answer with #7; questions 1 and 2 have defaults already shown in the mockups |

## Blocked or open

| What | Waiting on | Notes |
|---|---|---|
| All Release 1 feature work | Mockups approval (#7) | Epics #8 to #11 are blocked by #7 |
| Offline backup key as a staging controller | Owner | Runbook step 2; staging has only the owner identity and the CI key |
| Production canisters | Owner, after Release 1 is ready | Runbook step 5; owner-only spend |
| Bank choice for feeds | Owner | Open question in the design doc: which US banks |

## Next

1. Owner approves or revises the mockups (#7) and answers #29; record the answers in `docs/decisions/`.
2. Break each Release 1 epic into sub-issues with full metadata (see CLAUDE.md).
3. Build Release 1 module by module; each merge lands on staging.
