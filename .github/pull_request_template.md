<!-- Title: conventional commit, e.g. feat(expenses): add receipt photo upload
     Every section is required. The "Metadata" check (scripts/check-pr-metadata.sh, run it before pushing) fails if the linked issue,
     a type label, or the risk section is missing. See CLAUDE.md. -->

Closes #

## What changed

## Why

## Reference
- Area: <!-- e.g. area: frontend, area: organization -->
- Milestone: <!-- e.g. Release 1 -->
- Design or mockup: <!-- link to the approved mockup or doc section, or "n/a" -->

## Choices I made
<!-- Reversible decisions taken without asking, so the owner can overturn them. "None" if none. -->

## Acceptance criteria met
<!-- Copy the criteria from the linked issue and tick each one. -->
- [ ]

## Risk and security impact
<!-- What could break, data or permission changes, Candid compatibility, cycles cost.
     Write "Low: <why>" if there is none. -->

## Docs and decisions
<!-- Required when this PR touches hosting, security, deploy workflows, icp.yaml or Candid. -->
- [ ] `docs/STATUS.md` updated (a Done row goes in its own file under `docs/status/`), or nothing in it changed
- [ ] Decision record added in `docs/decisions/`, or no decision changed

## How it was tested
- [ ] CI passes (Rust, Frontend, Security)
- [ ] Candid changes are backward compatible (or the PR says why not)
- [ ] Tested on staging after merge, if user-facing
