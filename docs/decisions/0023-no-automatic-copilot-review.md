# 0023. No automatic Copilot code review; save Actions minutes

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the project chat ("Keep it off"), after removing the rule from the "Copilot code review" ruleset themselves; issue #139
- Amends [0010](0010-copilot-as-helper.md) point 1

## Decision

Copilot no longer reviews pull requests automatically. The ruleset "Copilot code review" keeps only its deletion and force-push protections for `main`. Claude still reviews every PR before merging, and anyone can still ask Copilot for a review by hand on a single PR. The rest of 0010 stands: Copilot takes only `copilot`-labeled issues, and Claude reviews and merges its PRs.

The Codespaces prebuild is also removed (owner, same day); nobody develops in Codespaces.

## Why

Since June 2026, each Copilot review on a private repository bills GitHub Actions minutes. Measured on 2026-12-11 to 13 it used about 250 minutes in 30 hours (re-reviewing every push), and the Codespaces prebuild used about 1,000 (23 minutes per push to `main`). The repo ran out of included minutes. Copilot review was advisory and never a required check, so removing it doesn't change what protects `main`.

## Rejected alternatives

- Copilot reviews each PR once (rule kept, "Review new pushes" off): cheaper than before, but the owner chose to keep it off.
- Keep everything and pay for extra minutes: spends money on an advisory check.

## Consequences

- CLAUDE.md and `.github/copilot-instructions.md` no longer say Copilot reviews every PR.
- Turning it back on is a ruleset setting (Settings, Rules, "Copilot code review", "Automatically request Copilot code review"); a new record should say so.
- Usage numbers and the CI trims: [testing.md](../testing.md#ci-minutes), #139.
