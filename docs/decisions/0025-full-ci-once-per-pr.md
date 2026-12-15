# 0025. Full CI runs once per PR, when it is ready

- Status: Accepted (post-merge CI on `main` amended by [0052](0052-staging-deploys-for-big-updates.md): Rust runs there again)
- Approved: 2026-12-13 by the owner, on the decision card in the project thread ("Run full checks once, when ready", answered "Go ahead"), and "Follow number 3 then" for Benchmarks and Reproducible build on `main` only, for issue #164
- Amends [0006](0006-ci-cd-and-releases.md) (CI runs on every PR and every push to `main`)

## Decision

- **Before a PR is ready**, each push gets one quick job (`CI quick` / Quick): format, lint, unit tests, frontend typecheck and tests. It is not a required check.
- **When the PR is done**, the author adds the `ready` label. That starts the full CI on the PR branch (Rust with integration, upgrade, Candid and cycle tests; Frontend; Security). Each later push while the label stays runs it again. The required checks (Rust, Frontend, Security) only exist once it runs, so a PR can't merge without it.
- **After merge**, CI on `main` runs only Changes, Warm Rust cache, Benchmarks and Reproducible build. Benchmarks and Reproducible build run on `main` only, never on PRs; neither is a required check. If either fails on `main`, staging doesn't deploy until a fix merges. Branch protection requires the branch to be up to date with `main`, so the squash commit's tree is the tree the full CI passed.
- Label PR runs only when a PR opens or reopens.
- Authors push in fewer, larger steps: commit locally as often as you like, push when a piece works.

## Why

After #139 a busy day still billed about 1,234 Actions minutes (~$7 over the free tier). Most of it was the full suite on every push to every PR (37 runs) and again on `main` after each of 14 merges. Running it once per PR and not repeating it after merge cuts CI to roughly half (~$60 to $80 a month at that pace instead of ~$150 to $170) with the same checks before anything merges.

## Rejected alternatives

- Keep CI on every push: most feedback, highest cost.
- Self-hosted runner: cheapest per minute, but a machine to keep running and secure.
- Drop CI and test locally: no guarantee anything was tested before merge.

## Consequences

- A PR without `ready` can't merge; its required checks show "Expected". Forgetting the label is the most likely snag.
- A benchmark budget miss or a build mismatch shows up after merge, not before. Fix it in the next PR; staging waits for it. Run the benchmarks locally (testing.md) before labeling a change to heavy screens.
- Integration, upgrade and Candid failures surface later (after `ready`, not on the first push). Run `cargo test -p integration-tests` locally before labeling when a change touches canisters.
- Dependabot PRs can't start the full run themselves (read-only token). Start it with `gh api -X POST repos/thongton11314/Self-Business-OS/actions/workflows/ci.yml/dispatches -f ref=<branch>`.
- Files: `.github/workflows/ci.yml`, `.github/workflows/ci-quick.yml`, `.github/workflows/labeler.yml`, `docs/testing.md`, `CLAUDE.md`, `.github/copilot-instructions.md`.
