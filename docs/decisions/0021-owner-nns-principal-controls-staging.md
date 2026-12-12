# 0021. The owner's NNS app principal also controls staging

- Status: Accepted
- Approved: 2026-12-12 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdReqpb9JU26FdqgT6wfYqFN) (owner access only): "Sure, make my NNS ID become a controller too", with principal `lxm4i-4t3s4-ni2pq-i2rha-p656u-6duve-ucci2-ze56i-m4vgt-utdrz-vae`. Issue #124.

## Decision

| Topic | Decision |
| --- | --- |
| Staging controllers | Add the owner's NNS app principal (`lxm4i-…-vae`) as a controller of every staging canister, beside the owner identity, the backup (once created, #33) and the CI deploy key. |
| How | A manual GitHub workflow, **Add staging controller**, runs as the CI staging deploy key. It only adds a principal and never removes one. Staging only. |
| Production | Unchanged: production keys never touch CI, and production controllers are set by the owner from the runbook. |

## Why

The organization canister ran out of cycles during a staging upgrade (2026-12-12). The owner topped it up from the NNS app on a phone. As a controller there, the owner can see each canister's balance and top up without a laptop. This follows the project rule to avoid using the owner's laptop when a step can be done another way.

## Rejected alternatives

- **Laptop CLI only:** works, but the owner asked not to depend on the laptop.
- **Let the CI key top up:** it would need a funded cycles account, which means spending without the owner (0007, 0009).

## Consequences

- A controller can upgrade, stop or delete a canister. Only the owner's own principals are added, and each run is logged in Actions with the principal it added.
- Removing a controller stays a deliberate runbook step (`--remove-controller`). Always keep at least two.
- The cycles alerts planned for the admin portal (#31) still apply. This gives the owner a manual view meanwhile.
