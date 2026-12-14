# 0040. Staging may take an owner-approved Candid break for a set time

- Status: Accepted
- Approved: 2026-12-14 by the owner, on the decision card "Allow staging to accept this one interface change so it updates again?" in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdReqpb9JU26FdqgT6wfYqFN) ("Allow it for 24 hours"), and by reviewing PR #349

## Decision

When a change breaks the Candid interface on purpose, the owner can allow it on staging for a set time: `build/staging-candid-break-until` holds a UTC time, and until then `scripts/staging-deploy.sh` deploys with `--yes`. The first use (#346) covers the new cases in `AlertKindKey` (OverBudget), `NodeKindKey` (Region, District) and `TaskKind` (Budget), until 2026-12-15 12:00 UTC. Production deploys never read the file.

## Why

`icp deploy` refused every staging deploy from 03:41 UTC on 2026-12-14. The only client of these methods is this repo's frontend, deployed in the same step, so nothing breaks for users. Reworking the three features to keep the old answers unchanged would add clutter for no user benefit.

## Rejected alternatives

- Rework budgets, regions and over-budget alerts into new methods: slower, and leaves duplicate methods behind.
- A permanent bypass: hides the next accidental break.

## Consequences

- Each new break needs the owner's approval again: a new time in the file, reviewed through CODEOWNERS.
- CI now compares each PR's `.did` with `main` in the full run too (#346, PR #348), so breaks fail before merge.
- Production will see the same break on its first deploy; the owner's production script decides that separately.
