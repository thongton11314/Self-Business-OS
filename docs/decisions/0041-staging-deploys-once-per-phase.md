# 0041. Staging deploys once per phase

- Status: Superseded by [0052](0052-staging-deploys-for-big-updates.md)
- Approved: 2026-12-14 by the owner, in the project chat ("Sure, how about every phase?"), for issue #351
- Supersedes [0024](0024-staging-deploys-at-most-hourly.md) (staging at most once an hour)

## Decision

Staging no longer deploys on its own. The **Deploy staging** workflow runs only from its Run workflow button (or an API dispatch):

- Claude dispatches it when a phase lands on `main`: a finished feature group or milestone, usually several merged PRs. It checks the run and the smoke test, then checks user-facing work on staging.
- Urgent fixes, and a commit about to be released (the release gate needs staging to have run it), are dispatched right away.
- The owner can press it any time.

The budget guard and the monthly cap stay as they are.

## Why

Each staging upgrade costs about 14B cycles (about 1.6 cents). Idle, staging burns well under a cent a day, but busy development deployed it up to hourly, which drained its balance and set off low-cycles alerts. A few deploys per phase costs a small fraction of that.

## Rejected alternatives

- Every 4 hours on a timer: still deploys half-finished work many times a day.
- Keep hourly and top up more often: spends the owner's cycles for no benefit.

## Consequences

- Work merged mid-phase isn't on staging until the phase deploy; "deployed to staging" in the definition of done is met by that deploy.
- Fewer staging deploys means fewer staging checks of each migration; CI's upgrade tests still run on every PR.
