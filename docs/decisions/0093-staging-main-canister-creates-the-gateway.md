# 0093. Staging's main canister creates the assistant gateway

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdX3nfHbsccfmU2Xk4sP7LyE) (owner access only): "Ok" to option 2, after "Go ahead" and "Good to go" for creating the gateway with 1T cycles on staging only. Issue #697.

## Decision

| Topic | Decision |
| --- | --- |
| Who creates it | Staging's organization canister creates the assistant gateway (0085, #677) on its own subnet through the management canister, paying the fee and the load from its own balance. |
| How | A staging-only call, `staging_create_assistant(controllers, cycles)`, in the staging-tools build (0087). A manual workflow, **Staging: create assistant gateway** (type `CREATE`), builds that variant from the commit staging runs, upgrades staging to it, makes the one call and puts back the exact module, checking its hash. |
| Controllers | The organization canister's own controllers, read at run time: the owner identity, the owner's NNS principal (0021), the backup and the CI staging key. The run stops unless the directory, files and frontend canisters have exactly the same set (the owner asked, 2026-12-17: "Make sure it has the same controller as other"). The organization canister itself is not one. |
| Limits | At most 1T cycles loaded. The main canister must keep 2T after paying. One gateway only: refused once the audit trail shows a creation or staging already has its gateway id. Controllers only; audited as `ops.staging_create_assistant`. |
| After | The run summary shows the id. It goes into `.icp/data/mappings/staging.ids.json` on the #677 PR; the next Deploy staging installs the gateway. |
| Production | Not covered. The production gateway needs the owner's separate approval. |

## Why

The CI staging key can't create canisters (it has no cycles of its own), and the owner asked not to use their laptop. The NNS app can't pick a subnet, and the gateway must share the subnet of the organization canister for its composite query (0085). A canister creates others on its own subnet, so the organization canister can do it with cycles staging already has. The 0087 pattern keeps the call out of every normal and release build.

## Rejected alternatives

- **Owner's laptop with `scripts/create-canisters.sh`:** works, but the owner asked to avoid the laptop.
- **NNS app:** picks a random subnet, so the gateway's composite query to the organization canister would fail.
- **A funded cycles account for the CI key:** gives CI spending power without the owner (0007, 0009, 0021).
- **The call in the normal build:** a permanent canister-creating method in production code for a one-off.

## Consequences

- Needs one staging deploy after this merges (so staging runs a build with the tool), and one after the id is added (to install the gateway).
- Until the #677 PR counts the gateway in staging's canister list, the staging budget guard sees the cycles moved out of the main canister (about 1.5T) as spend. The cap (3.45T a month) has room.
- The same pattern can create other staging canisters later, with its own decision.
- Code: `canisters/organization/src/staging_tools.rs`, `canisters/organization/core/src/staging_tools/assistant.rs`, `scripts/staging-create-assistant.sh`, `.github/workflows/staging-create-assistant.yml`, `tests/integration/src/bin/staging_create_assistant.rs`.
