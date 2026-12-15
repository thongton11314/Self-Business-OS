# 0062. Staging scenario keys come from the staging deploy key

- Status: Proposed (accepted when the owner approves the PR that adds it)
- Approved: pending. The owner asked on 2026-12-15 to "approve ahead base on your best recommendation" and to "deploy to staging and run the real-business" once development is finished; the recommendation was one revocable Admin key for the runner ([0053](0053-real-scenario-in-the-staging-organization.md) #4). This record settles where that key comes from. Tracked in #431.

## Decision

1. Every scenario person's sign-in key on staging (the runner, Avery, and the 23 people the runner invites) is derived from the staging deploy key that already sits in the `staging` GitHub environment: `sha256` of the deploy key, then `sha256` again with a scenario label, then `sha256` with each person's name. No new secret is created.
2. The manual **Scenario on staging** workflow derives the keys at run time, in a temporary icp-cli home that is deleted when the step ends. Nothing is printed except the runner's public sign-in ID.
3. The keys are app sign-ins only. None is a canister controller. The runner is Admin only because the owner grants it in the app, and the owner can take that away at any time.
4. This replaces the "secret seed kept only as a GitHub secret" in 0053 #4. Everything else in 0053 stands.

## Why

Claude can't set GitHub secrets from its sessions, and the owner shouldn't have to create one by hand. Whoever holds the deploy key controls staging already, so deriving the app keys from it adds no new power to steal. The same people come back on every run with nothing stored between the stages.

## Rejected alternatives

- A new `SCENARIO_SEED` secret: one more secret for the owner to create and rotate, for no gain in safety on staging.
- A key generated inside the job and thrown away: the runner would change every run, and the owner would have to grant Admin again each time with a 24-hour wait.
- Keys kept in Claude's cloud machine: lost when the session ends, and outside the repo's controls.

## Consequences

- Rotating the staging deploy key (runbook step 3) changes every scenario person. The old runner stays an Admin until the owner removes it; run stage `principal` again and grant the new ID.
- Production is untouched: production keys never touch CI, and the workflow only targets staging.
- Workflow and script changes request the owner's review (CODEOWNERS).
