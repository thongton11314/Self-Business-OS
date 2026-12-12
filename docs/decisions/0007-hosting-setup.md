# 0007. Hosting setup: confidential subnet, controllers, keys

- Status: Accepted. Staging live; production not created yet.
- Approved: 2026-12-11 by the owner ([hosting runbook](../hosting-runbook.md))

| Item | Decision |
|---|---|
| Subnet | Every canister on the confidential (AMD SEV-SNP) subnet `re2t4-faa75-v3vhk-kdmdr-uyrkl-aik2l-ixd6u-p3fyr-zlfkc-6c5af-zae`; `scripts/create-canisters.sh` always targets it |
| Canisters | `directory`, `organization`, `files`, `frontend`, per environment |
| Staging IDs | In [`.icp/data/mappings/staging.ids.json`](../../.icp/data/mappings/staging.ids.json); app at https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io |
| Staging controllers | Owner's Internet Identity and the staging-only CI deploy key. The offline backup key is not added yet (open item in STATUS) |
| Production controllers | Owner and offline backup key only. Never a CI key |
| CI deploy key | `ICP_STAGING_DEPLOYER_PEM`, a GitHub secret in the `staging` environment only; revocable anytime |
| Secrets | No keys, PEM files or seed phrases in the repo or chat. Canister IDs and principals are public |
| Cost | Cycles bought with the owner's ICP; storage about $13.70 per GiB per year |
