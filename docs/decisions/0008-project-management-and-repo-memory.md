# 0008. Project management, and the repo as the source of truth

- Status: Accepted
- Approved: 2026-12-12 by the owner ([proposal](https://claude.ai/artifact/95M6QTQjZYoZtS5Vmw2u2T), approved in the project thread; additions requested by the owner the same day)

## Decision

- **Repo is the memory.** Claude project memory is off, so decisions live in `docs/decisions/`, current state in `docs/STATUS.md`, design detail in `docs/design/`, and working rules in `CLAUDE.md`. A PR that changes a decision or the project state updates these in the same PR.
- **Every task is an issue** with type and area labels, a milestone, a parent epic, acceptance criteria, a design reference and a risk note. Enforced by the `PR and issue metadata` workflow.
- **Board:** [project 15](https://github.com/users/thongton11314/projects/15). Statuses Backlog, Needs owner, Ready, In Progress, Review, Pushback, Blocked, Done, moved by built-in workflows and the `Project board` Actions workflow ([0011](0011-board-automation-token.md)). Fields: Priority, Effort, Start date, Target date.
- **Milestones** are releases: M0 Foundations, M1 Mockups approved, Release 1, Release 2 Payroll, Release 3 Vietnamese UI.
- **Owner attention:** anything that needs the owner is labeled `needs-owner` and assigned to them, which emails them.

## Consequences

The `Metadata` check fails PRs that touch hosting, security, deploy workflows, `icp.yaml` or Candid interfaces without also changing `docs/`. Use the `no-docs-needed` label only when the change truly alters no decision or state, and say why in the PR.
