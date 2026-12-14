# 0024. Staging deploys at most once an hour

- Status: Superseded by [0041](0041-staging-deploys-once-per-phase.md)
- Approved: 2026-12-13 by the owner, on the decision card in the project thread ("At most hourly"), for issue #156
- Amends [0006](0006-ci-cd-and-releases.md) (staging row: "every merge deploys staging")

## Decision

Staging deploys the newest `main` that passed CI, at most once an hour:

- When CI passes on `main` and the last deploy was over an hour ago, it deploys at once.
- Otherwise a catch-up run every 2 hours deploys the newest passing `main` that isn't on staging yet.
- The **Deploy staging** button (Run workflow) deploys `main` at once, any time.

The monthly staging cap (`STAGING_MONTHLY_CYCLES_CAP`) goes up to about 3T cycles (~$4); the owner sets it.

## Why

Each organization canister upgrade costs about 14B cycles (~$0.02, measured in #155), and busy days have 10 to 15 merges, so deploying every merge cost about $6 to $8 a month on staging. At most hourly cuts that roughly in half and still lets work be checked on staging within the hour or two after it merges.

## Rejected alternatives

- Every merge: fastest feedback, highest cost.
- Nightly plus the button: cheapest (~$0.60 a month), but staging lags `main` by up to a day.

## Consequences

- "Merged, deployed to staging, checked there" (definition of done) can take up to about two hours, or press the button.
- The catch-up run costs about 360 Actions minutes a month at most (a 1-minute check every 2 hours).
- `.github/workflows/deploy-staging.yml`, `docs/hosting-runbook.md`, `CLAUDE.md`, `README.md`.
