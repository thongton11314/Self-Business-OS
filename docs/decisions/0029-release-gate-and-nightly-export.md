# 0029. Release gate instead of a required PR build check; nightly export by a controller-only method

- Status: Accepted
- Approved: 2026-12-13 by the owner in the project thread ("You have my approval to follow your recommendation to finish this application"), answering the three questions in #209
- Amends [0006](0006-ci-cd-and-releases.md) (release pipeline) and [0017](0017-pre-production-review-answers.md) #3 (how the nightly export runs). Keeps [0025](0025-full-ci-once-per-pr.md) as it is.

## Decision

| # | Question (#209) | Decision |
| --- | --- | --- |
| 1 | Reproducible build as a required PR check (#43) | No. Reproducible build stays on `main` only (0025). The Release workflow refuses any commit unless CI passed on `main` with Reproducible build and Deploy staging deployed that exact commit, and the release build's Wasm hashes must equal the ones staging runs (`scripts/release-gate.sh`, PR 210). |
| 2 | Staging timer flag (#43) | None. Timers cost about 3.4B cycles a day in all; upgrades are the cost, already limited to hourly by 0024. The cycles monitor watches the monthly cap. |
| 3 | Who runs the nightly encrypted export (#34) | A controller-only export method in the organization canister: same age encryption to the owner's key, same audit entry, built after #194 (keys out of the export) lands. A script on the owner's computer, run nightly by their scheduler, saves the `.age` file to their cloud drive folder. No app grant for a CLI key. |

## Why

1. Gets #43's goal (what the owner deploys is what was tested) without undoing 0025's Actions-minutes saving, and is stronger: the release must byte-match staging.
2. Measured costs (hosting-incidents.md) show timers aren't the spend.
3. Controllers can already download full snapshots, so a controller export adds no access; a long-lived CLI key with an Admin grant would.

## Rejected alternatives

- Reproducible build on every `ready` PR as a required check: 3 to 16 more CI minutes per PR.
- A staging flag slowing timers: canister change for no measurable saving.
- An Admin grant for a CLI identity; or no nightly automation (weekly snapshots and manual exports only).

## Consequences

- #43 closes with PR 210. #34's nightly part is #227, blocked by #194.
- Runbook "Ship to production" and "Weekly offsite backup" describe the gate and the export.
