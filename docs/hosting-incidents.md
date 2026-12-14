# Hosting incidents and costs

Every ICP or CI hosting failure, what it cost, why it happened, what fixed it, and the test or check that now catches it. Add a row in the same PR as the fix. Tracking issue: #155. Watching: the `Cycles monitor` workflow ([runbook](hosting-runbook.md#cycles-monitoring)).

## Incidents

| Date (UTC) | What happened | Impact | Cause | Fix | Now caught by |
|---|---|---|---|---|---|
| 2026-12-12 to 13 | Staging organization canister ran out of cycles; upgrades failed with "out of cycles" | ~1.2T cycles (~$1.60) burned overnight with no deploys; staging stuck on old code until the owner topped up | The email timer re-armed itself every round when an email was queued and email (Resend) wasn't connected | #151, PR 152: re-arm only after a run that tried to send | `integrations::a_queued_email_without_a_connection_does_not_spin_the_timer`; `cycles::backend_canisters_burn_nothing_while_idle`; monitor spike alert |
| 2026-12-12 to 13 | Staging budget guard showed 0.43T spent when ~1.4T had been | The $2 monthly cap could be passed without the guard noticing | After a top-up the total rose above the month's baseline, so earlier spend was hidden | #155: a rise since the last deploy moves the baseline up | Monitor table per canister (real burn) |
| 2026-12-13 | Every staging deploy failed its smoke test | Staging showed new code but the deploy run was red | The files canister's `inspect_message` rejected `health`, which the smoke test calls as an update | #153, PR 154 | Smoke test after each deploy |
| 2026-12-12 to 13 | GitHub Actions stopped (spending limit) | No CI or deploys until the owner raised the limit | ~4,600 billed minutes in 30 hours (image rebuilt every run, Codespaces prebuilds, bots, Copilot re-reviews) | #139, PR 140; decision [0023](decisions/0023-no-automatic-copilot-review.md) | [testing.md](testing.md#ci-minutes) |

## Measured costs

From PocketIC (charges like a 13-node application subnet), 2026-12-13, `tests/integration/tests/cycles.rs`. 1T cycles is about $1.35.

| What | Cycles | Notes |
|---|---|---|
| Upgrade, organization canister | ~22B (~$0.03) | 10 MB Wasm with SQLite, measured 2026-12-14; CI fails over 30B. Cost follows Wasm size: it reached 30.3B at 13.6 MB before release builds dropped the name section (`strip = "symbols"`, #408) |
| Upgrade, files / directory | ~1.7B / ~0.5B | |
| Idle, organization canister | ~3.4B a day (~0.1T a month) | ~100 MB memory; grows with data |
| Square read (replicated outcall) | ~38M per call | [outcalls-spike.md](design/outcalls-spike.md) |

Rough monthly cost, after #151:

| Environment | Estimate | Driven by |
|---|---|---|
| Staging | Well under $1 a month (deploys once per phase, [0041](decisions/0041-staging-deploys-once-per-phase.md)); hourly was $2 to $4 on busy months, every merge $6 to $8 | Each organization upgrade is ~$0.02; idle is ~$0.30 |
| Production, one business | $0.50 to $1 | Idle storage, Square reads every 15 minutes, email; releases a few times a month |

The freezing threshold is a reserve, not spend: ICP refuses to run or upgrade a canister unless it keeps that many days of idle cost (staging 30 days, production 180). An upgrade also needs enough on hand to prepay its instruction limit, so keep a few hundred billion cycles above the reserve in the organization canister.
