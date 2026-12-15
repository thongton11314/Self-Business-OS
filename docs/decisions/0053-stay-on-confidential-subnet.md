# 0053. Stay on the confidential subnet

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread for #446: "4. Security purpose is fine." (answering whether to move off the confidential subnet to save cycles)
- Confirms [0001](0001-platform-icp-rust.md) and [0007](0007-hosting-setup.md)

## Decision

Every Business OS canister stays on the confidential (AMD SEV-SNP) subnet `re2t4`, for staging, production and customer installs. Cost work happens in the code, deploy cadence and timers, not by moving canisters. Moving any canister to another subnet is the owner's call and needs a new decision record.

## Why

- The books, pay, customer contacts and keys sit in canister memory. On the confidential subnet node operators can't read that memory; that is the privacy promise behind 0001, 0017 and 0034.
- By ICP's price list, SEV subnets scale by `n / 7` (standard ones by `n / 13`), so the 7-node confidential subnet costs the same per operation as a 13-node standard subnet. Moving would not have lowered the price of a call.
- The money went to deploys and timers, not to calls ([icp-playbook.md](../icp-playbook.md#2-where-our-cycles-actually-went)): the 500-person load test puts a full working day at ~34B cycles (~$0.05).

## Rejected alternatives

- Move everything to a standard subnet: loses the memory privacy, saves nothing per operation by the price list.
- Move only the website and files canisters: no saving by the price list; files hold receipts and documents, so they'd lose memory privacy too. Can be revisited for capacity, not cost.

## Consequences

- `scripts/create-canisters.sh` and `scripts/new-install.sh` keep targeting `re2t4`.
- Cost reductions are measured with the load test and benchmarks ([testing.md](../testing.md)) before and after each change (#446).
