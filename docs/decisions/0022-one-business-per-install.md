# 0022. One business per install, with a path to new customer installs

- Status: Accepted
- Approved: 2026-12-12 by the owner, in the project chat ("Sure", answering the plan below); tracked in #126

## Decision

Business OS stays one business per install: each business gets its own separate set of canisters (directory, organization, files, frontend) and its own data. Nothing in the app is tied to one business or one install's canister IDs, so the same release can be installed again for another customer. After Release 1 we add a repeatable "provision a new customer install" path (#126) and a hand-over checklist for selling an install outright.

This keeps three options open: the owner runs it only for their own business, sells it to many businesses (one install each), or sells it outright.

## Why

The owner may later sell Business OS to other businesses, or sell the product itself. A separate install per business keeps each customer's data isolated by the canister boundary, keeps the access model and audit trail per business as designed, and costs far less than rebuilding the app as one shared multi-tenant service. A buyer of the whole product gets a codebase that can be installed anywhere.

## Rejected alternatives

- One shared canister set for many businesses (multi-tenant): a large rebuild of the data model, access checks and backups, and one customer's bug or cycles shortage reaches every customer. Can still be added later if demand needs it.
- Keep it single-business with no provisioning path: cheapest now, but every new customer would need hand work and leaves install-specific details in the code.

## Consequences

- Rule for all work: no business names, canister IDs or origins hard-coded in app code. Install-specific values live in `.icp/data/mappings/<env>.ids.json`, the environment config and canister settings. Tests may use fixed IDs.
- Known exception: `canisters/organization/src/probe.rs` checks the staging organization ID; it is temporary and goes with #70. (Removed by #258.)
- Each install has its own owner, invites, deploy key (one GitHub environment per install) and cycles. Creating an install spends cycles, so each needs the owner's approval; production rules (0001 to 0021) apply per install.
- #126 (after Release 1): provisioning workflow and a hand-over checklist (add the buyer as controller, remove the owner's keys on request).
