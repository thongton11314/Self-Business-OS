# 0051. A real-world scenario, run on staging inside the owner's organization

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread: decision cards "Where should the demo data run for the final staging check?" (option "Inside the current staging org") and "How should I act as real users on your staging organization?" (option "Invite a scenario runner as Admin"), and the messages "assume this is real scenario input from me, but you do it from your end to make sure that real case successful validation" and "We can do this after finish all development". Tracked in #430 and #431.

## Decision

1. The project keeps one versioned, synthetic but realistic scenario in the repo ([docs/scenario.md](../scenario.md)): three companies, six places, 24 people and a quarter of daily activity, entered only through the public methods as the person who would act. It is the shared data for tests and future development.
2. It is not labeled as a demo. Names are realistic and made up; a quiet marker (tax ids starting `99-0431`, `example.com` emails) lets the records be found later.
3. On staging it goes into the owner's current organization, next to the owner's own company, after all development is finished (#431).
4. To act as real users there, the owner adds one "scenario runner" key as Admin (it starts after the usual 24-hour wait). The runner invites everyone else through the real invite and hiring flows. Each person's key is derived from one secret seed kept only as a GitHub secret, used by a manual workflow. The owner can revoke the runner at any time.

## Why

The owner wants proof that real cases work end to end, not a separate demo. One business per install ([0022](0022-one-business-per-install.md)) means a separate demo install would cost cycles; running inside the staging organization is free and uses the real build. Only the owner can add an Admin, and the app's flows (invites, clock-ins, approvals) need each person's own key, so one revocable Admin is the smallest access that covers it.

## Rejected alternatives

- A separate demo install on ICP: costs cycles and isn't where the owner works.
- A local replica only: the same code, but never proves staging.
- The owner entering the scenario by hand: slow and only partly covered.

## Consequences

- The scenario test runs in the Rust job (about 3 minutes) and pins its counts and balances, so any change to them is deliberate: bump `SCENARIO_VERSION` and update the docs.
- Setting the GitHub secret, the workflow and the owner's Admin grant are #431's work, done after development is finished. Workflow changes request the owner's review (CODEOWNERS).
- Findings go into issues (first: #435).
