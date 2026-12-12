# 0009. Claude merges to main; the owner approves production

- Status: Accepted. Amends [0003](0003-security-by-design.md) #19. Test-only CI changes amended by [0020](0020-integrations-and-test-merges.md).
- Approved: 2026-12-12 by the owner, in the project chat ("OK" to the recommendation to keep Claude merging for speed, with production owner-only)

## Decision

- Claude reviews each PR and merges it to `main` once the required checks pass (Rust, Frontend, Security, Metadata).
- The owner may review any PR. Changes to hosting, release and security config request the owner's review through CODEOWNERS.
- Production deploys need the owner's approval every time, and only the owner runs them ([0006](0006-ci-cd-and-releases.md)).

## Why

Waiting for the owner on every merge would slow development. Staging absorbs mistakes, and production stays behind the owner's own deploy.

## Consequences

The 0003 #19 wording "your review before anything merges to main" no longer applies.
