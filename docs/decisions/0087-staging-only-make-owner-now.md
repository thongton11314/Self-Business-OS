# 0087. Staging only: make someone an owner at once

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdUVb547Aq9EeH4MkvmwZLCy): decision card "Choose how to make Thanh co-owner instantly on staging" (option "Staging-only build switch"), after choosing "Staging only, instant" for "Skip the wait so Thanh becomes co-owner right away?"; then "Yes" to making the new person Owner and the owner's own account Global Admin. Tracked in [#667](https://github.com/thongton11314/Self-Business-OS/issues/667).

## Decision

1. A manual workflow, **Staging: make owner now**, makes someone who already has access an owner of the **staging** organization at once. The current owner either stays an owner too (co-owner) or becomes a Global Admin (as a handover with "Stay on as Global Admin" ends).
2. It skips what the app's own offers require (authenticator codes, confirmed emails, the 24-hour and 72-hour waits; 0042, 0050, 0051). It keeps: the new owner must already have access; an open handover between the same two people that ends the same way is finished by it, any other open handover refuses it; earlier roles end (0048), every owner is emailed, and it is audited (`org.owner.staging_make_owner`).
3. The call (`staging_make_owner`, controllers only) exists only in a **staging-tools** build of the organization canister. The workflow builds that variant from the commit staging runs, upgrades staging to it, makes the one call, and puts back the exact module staging ran before, checking its hash. Staging is therefore on its normal build before and after, and the release gate (staging hashes equal the release's) is unaffected.
4. **Production never gets it.** Releases and normal deploys build no features; `scripts/build-organization.sh` refuses the variant without the workflow's switch; `scripts/deploy-production.sh` refuses any build feature and checks every module hash against the release.
5. Production keeps every code, email and wait.

## Why

The owner wanted their partner made an owner on staging without waiting two days. Every wait is enforced inside the app, so skipping it needs different code. Building that code only into a short-lived staging variant keeps it out of production, and the staging deploy key that runs it can already replace staging's code, so it adds no new power.

## Rejected alternatives

- Remove the waits everywhere: the owner chose staging only.
- Keep the waits (second sign-in made Global Admin, then the co-owner offer, about two days): the owner chose instant.
- Run staging on a staging-tools build all the time: staging would stop matching the release build and the release gate would fail.

## Consequences

- Code: `bos_core::staging_tools` and the canister's `staging_tools` module (feature `staging-tools`, not in the `.did`); `tests/integration/src/bin/staging_make_owner.rs` makes the call; `scripts/staging-make-owner.sh` and `.github/workflows/staging-make-owner.yml` run it.
- It works only once staging runs a build that contains these files (the next Deploy staging after the merge).
- Each run costs about two organization upgrades on staging (roughly 60 to 120B cycles) and is under the staging monthly cap.
- Runbook: [hosting-runbook.md](../hosting-runbook.md#staging-make-someone-an-owner-at-once-0087).
