# 0006. CI/CD and release pipeline

- Status: Accepted (staging cadence amended by [0024](0024-staging-deploys-at-most-hourly.md); when CI runs amended by [0025](0025-full-ci-once-per-pr.md))
- Approved: 2026-12-11 by the owner ([design doc, "Deployment"](../design/business-os-design.md#deployment); [hosting runbook](../hosting-runbook.md))

| Rule | Decision |
|---|---|
| Code review | Claude reviews every change through a PR and may merge to `main` once CI passes (Rust, Frontend, Security, Metadata). Changes to hosting, release and security config request the owner's review via CODEOWNERS |
| Staging | Every merge to `main` deploys staging automatically (at most once an hour since [0024](0024-staging-deploys-at-most-hourly.md)). Staging spend capped at about $2 a month (`STAGING_MONTHLY_CYCLES_CAP`, enforced by `scripts/staging-budget-guard.sh`) |
| Releases | Continuous: a release goes out when work is done, tagged `vX.Y.Z`, built reproducibly with Wasm hashes in the GitHub release |
| Production | Only the owner deploys, every time, from their own computer with `scripts/deploy-production.sh` (rebuild, compare hashes, snapshot, upgrade, smoke test). CI has no production key |
| Notifications | Failed builds and release notes go to the owner by GitHub email (no extra mail service) |
| Merging | Squash only, linear history, branches deleted after merge |
