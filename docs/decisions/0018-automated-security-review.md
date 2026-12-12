# 0018. Security review before go-live is automated and in depth, not an outside reviewer

- Status: Accepted. Supersedes [0003](0003-security-by-design.md) #24 and [0017](0017-pre-production-review-answers.md) #6.
- Approved: 2026-12-12 by the owner, in the [project chat](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd) ("Yes" to dropping the outside security review in favor of an in-depth automated review plus Claude's checks, since the owner is the only developer). The owner's words are copied on [#48](https://github.com/thongton11314/Self-Business-OS/issues/48) as the durable record

## Decision

No outside reviewer is hired and no quotes are requested. Before real data or staff reach production, the canister code passes an in-depth automated security review plus Claude's own checks:

| Check | What it covers |
| --- | --- |
| Claude security review | Full review of all canister and frontend code against DFINITY's canister security guidelines and the 24 controls in 0003; findings filed as `type: security` issues |
| Highest-effort code review | Multi-reviewer correctness and authorization review of every canister method |
| Role-by-method test matrix | Every built-in role in operate and oversee mode against every method (#39) |
| Property and fuzz tests | Ledger invariants (debits equal credits, balances equal journals), Candid decoding of hostile input, upload and import size limits |
| Secret and personal-data scan | No keys, tokens or personal data in code, logs, fixtures or AI requests (0015 redaction tests) |
| Dependency and supply chain | cargo-deny, npm audit, Dependabot, reproducible builds (already in CI) |
| Owner walkthrough | The role matrix walkthrough with the owner from the design doc's "Before go-live" |

Every critical or high finding is fixed and re-checked before go-live; any finding left open needs the owner's written acceptance on its issue.

## Why

The owner is the only developer and wants to avoid the cost of an outside review. Automated review plus exhaustive role and invariant tests covers most of what a first review would check.

## Rejected alternatives

- Outside reviewer before staff use the app (0003 #24, 0017 #6): independent eyes, but a paid engagement the owner chose not to take.

## Consequences

- Residual risk: no independent human checks the code, so mistakes shared by the author and the automated reviewers can go unnoticed. Worth revisiting before a second organization joins (multi-tenant) or if the app ever handles payments.
- #48 becomes the automated review task; it still blocks real data in production.
- The design doc's threat table (#4), "Before go-live" list and security decision #24 now point here.
- The paid code scanning option (0010) stays a separate spending decision.
