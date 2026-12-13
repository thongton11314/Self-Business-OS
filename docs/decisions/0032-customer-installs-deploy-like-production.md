# 0032. Customer installs are set up and deployed like production

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the project chat ("Go ahead with your own intelligent if you think it is Optimal, Secured, Safe, reliable, and extendable. You have my permission to self decision"), for the #126 provisioning path that [0022](0022-one-business-per-install.md) approved. Each install still needs the owner's own run, because it spends cycles.

## Decision

A new customer install (#126) is a separate icp environment named by the owner. It has production's settings, and the owner sets it up and deploys it from their own computer:

- `scripts/new-install.sh <name> <owner-identity> <backup-principal> --cycles <amount>` adds the environment to `icp.yaml` and creates its canisters on the confidential subnet.
- The only controllers are the owner and the owner's backup.
- The cycles amount is chosen on every run. There is no default, and nothing is created until the owner types the install's name.
- Releases go out with `BOS_ENV=<name> scripts/deploy-production.sh` and roll back with `scripts/rollback-production.sh`. These are the same checks as production: a verified rebuild, freeze, snapshots and the smoke test.
- The first owner invite comes from `scripts/install-owner-invite.sh`, which writes the link to a private file and never prints it.
- An install gets no CI deploy key and no GitHub environment. This refines the line in 0022 that gave each install its own deploy key in a GitHub environment.

## Why

Production rules (0001 to 0021) apply per install (0022), and production has no CI deployer on purpose. A per-install key in GitHub would let whoever holds the repo's secrets change a customer's canisters. Making the cycles amount explicit on every run keeps each install's spend a deliberate owner choice.

## Rejected alternatives

- **A GitHub workflow that provisions installs:** it needs a funded identity and a controller key in GitHub secrets. That is a spending and security risk, for an action that happens rarely.
- **A default cycles amount, such as production's 2T:** it is easy to spend by accident. Production keeps its default because it is created once.

## Consequences

- Each install is an entry in `icp.yaml` plus `.icp/data/mappings/<name>.ids.json`. Install names are public, so use a code if a customer's name should stay private.
- Daily monitoring by GitHub covers staging and production only. For an install, the owner runs `scripts/cycles-monitor.sh <name>`, which uses production's thresholds.
- Handing an install to a buyer follows the runbook's hand-over checklist: add the buyer's principals, then remove the owner's only when the buyer asks.
