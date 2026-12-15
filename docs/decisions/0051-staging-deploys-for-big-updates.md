# 0051. Staging deploys when the owner asks or every 20 merges; main is validated after every merge without deploying

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project chat: "How about we only deploy to staging only major change, when we have big update" and "Is there any way that we can validate from after merge without deploying?" and "Ok let follow this, validate local then deploying to staging when I ask you, or on every 20 merge", for issue #439
- Supersedes [0041](0041-staging-deploys-once-per-phase.md) (once per phase). Amends [0025](0025-full-ci-once-per-pr.md) (CI on `main`)

## Decision

- **Staging deploys when the owner asks, or automatically every 20 merges.** Claude never dispatches a deploy on its own, not per PR and not per feature group; when a big update or an urgent fix is ready, it tells the owner and waits for the ask. The owner can also press the button any time. Separately, once 20 merges have landed on `main` since the last deploy, the workflow deploys by itself after CI on `main` passes.
- **The Deploy staging workflow backs this up**: a dispatch needs a reason (name the owner's request), and it skips if the last staging deploy was under 24 hours ago unless `urgent` is ticked (an urgent fix or release the owner asked for). The last deploy is read from the workflow's own run history, not a cache.
- **Every merge is validated without deploying**: CI on `main` runs the Rust job again (all PocketIC integration and upgrade tests, then the browser tests against a local replica, which costs no cycles) and uploads a screenshot of each browser test. Real-business scenario tests (PR 437) run in the same job once merged.

## Why

Measured 2026-12-13 to 15 by the cycles monitor: staging burned about 0.6 to 0.9T cycles a day (~$0.80 to $1.20), three quarters of it deploys. Each deploy costs about 30 to 60B on the organization canister (about 2 to 4 times the PocketIC estimate; the confidential subnet charges more) plus about 12B for the frontend's asset upload. Under 0041, 12 deploys ran in 12 hours. CI minutes are free since the repo went public ([0026](0026-public-repo.md)), so testing every merge on a local replica costs nothing.

## Rejected alternatives

- Once per phase (0041): in practice about one deploy per merged PR.
- At most every 3 hours, or nightly: still deploys work nobody is checking.

## Consequences

- Staging can lag `main` by up to 20 merges. "Checked on staging" in the definition of done applies at the big-update deploy; before that, the post-merge CI run and its screenshots are the check.
- Each big-update deploy upgrades several migrations at once on real data; CI's upgrade tests cover each one.
- Files: `.github/workflows/deploy-staging.yml`, `.github/workflows/ci.yml`, `frontend/playwright.config.ts`, `CLAUDE.md`, `docs/hosting-runbook.md`, `docs/testing.md`, `docs/hosting-incidents.md`.
