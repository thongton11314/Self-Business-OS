# 0010. GitHub Copilot helps; Claude stays primary

- Status: Accepted (point 1, automatic review, removed by [0023](0023-no-automatic-copilot-review.md))
- Approved: 2026-12-12 by the owner, in the project chat ("Sure, ensure that it work well with your, your decision is still primary"), for issue #18

## Decision

The owner has GitHub Copilot Pro+. Copilot is used as a helper, under Claude:

1. **Automatic Copilot code review** runs on every PR to `main` through a repository ruleset. It is advisory: it is not a required check and it cannot block a merge.
2. **Copilot coding agent** takes only issues that Claude labels `copilot`: small, well-specified tasks that meet the definition of ready (for example a bug fix with a clear repro, a test, a docs fix, a dependency bump that needs code changes). Claude decides which issues get the label.
3. **Claude reviews and merges** every Copilot PR under the same rules as its own: required checks green (Rust, Frontend, Security, Metadata), PR template filled, acceptance criteria met.
4. **Claude's judgment wins.** Copilot review comments are input. Claude fixes what is right and replies briefly on what it rejects and why.
5. **Copilot never merges, never deploys, never decides.** Anything needing an owner decision follows [0008](0008-project-management-and-repo-memory.md) and the rules in `CLAUDE.md`.

## Not now: code scanning and Copilot Autofix

Code scanning (CodeQL) on a private repository needs GitHub Code Security, a paid add-on. That spends money, so it waits for the owner's explicit decision. Copilot Autofix depends on code scanning, so it is off too. The `Security` CI job (cargo-deny) and Dependabot keep covering dependencies.

## Why

Copilot credits are already paid for. Using them on routine review and small tasks frees Claude for design-level work, while one primary keeps decisions consistent and recorded in the repo.

## Consequences

- Copilot may repeat earlier comments on re-review; Claude ignores repeats it already answered.
- A Copilot PR that fails `Metadata` is fixed by Claude (or Copilot when asked) before merge, like any other PR.
