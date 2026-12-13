# 0026. The repo is public

- Status: Accepted
- Approved: 2026-12-13 by the owner, who made the repo public in GitHub settings and said so in the project thread ("I change to public. Don't do anything that compromise the code"), after the trade-offs were explained there

## Decision

`thongton11314/Self-Business-OS` is public. GitHub Actions minutes on standard runners are free for public repos, so CI cost stops being a constraint.

## Why

Private-repo Actions minutes were running about $150 a month at the pace of 2026-12-12 to 13 (#139, #164), and GitHub stopped starting jobs when the spending limit was hit. Public source is normal for ICP apps: anyone can rebuild the Wasm and compare it with the module hash on ICP. Business data lives in the canisters, not in the repo.

## Rejected alternatives

- Stay private and keep trimming CI ([0025](0025-full-ci-once-per-pr.md) still applies): cheaper, never free.
- Self-hosted runner: cheaper per minute, but a machine to run and secure.

## Consequences

- Everything in the repo and its history is readable by anyone, including forks made while public; switching back to private doesn't recall copies. Never commit keys, personal data or customer details (already the rule).
- Fork PRs can run workflows: secret-holding jobs must skip them. Hardening and the owner's settings: [hosting runbook, "The repo is public"](../hosting-runbook.md#the-repo-is-public-0026).
- Production's environment can now require the owner's approval in GitHub at no cost.
