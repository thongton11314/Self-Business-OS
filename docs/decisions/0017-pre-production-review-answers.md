# 0017. Pre-production review answers: contacts, files, backups, drills, monitoring, security review

- Status: Accepted (#6 superseded by [0018](0018-automated-security-review.md): no outside reviewer)
- Approved: 2026-12-12 by the owner, on six decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdL6keZCBkR9VAPcTcJDrnAo), for issue #32. Each answer is also recorded on #32. Amends [0001](0001-platform-icp-rust.md) (files canister), [0002](0002-architecture.md) #6 (backups) and #8 (scale), [0003](0003-security-by-design.md) #21 and #23 (tested copies and restore drills), and [0014](0014-b2c-customers.md) (customer privacy).

## Decision

| # | Topic | Decision |
| --- | --- | --- |
| 1 | Customer contact details | Customer phone and email stay readable inside the organization canister on the confidential subnet. Only managers and the owner see them, every view is logged, and Square customers are matched through a keyed hash (blind index). vetKeys end-to-end encryption stays for salary, date of birth and home address. Staff still see first name, last initial and visit history (0014). |
| 2 | Files | One files canister per organization, not one shared. Today's `files` canister is the owner's organization's. Uploads go through short-lived tickets issued by the organization canister. More files canisters are added per organization as each fills (0002 #8). |
| 3 | Offsite backups | Weekly snapshot download of every production canister to the owner's computer, plus a nightly export encrypted to the owner's public key and saved to the owner's cloud drive. The drive only ever holds encrypted files. |
| 4 | Restore drills and production-copy tests | Run in a temporary drill canister whose only controllers are the owner and the offline backup key, deleted after each drill (about $1.35 of cycles each). Production data never goes into staging. Replaces "test restore into staging" (0002 #6) and "tested on a copy of production" in staging (0003 #21). |
| 5 | Monitoring | A monitor identity that can only read canister status (cycles, memory, module hash, controllers) is added to each canister's status viewers. A daily GitHub Action opens an issue for the owner when cycles or memory run low. It has no controller rights. |
| 6 | Independent security review | Quotes from two or three ICP security reviewers are requested now; the review is booked for when Release 1 code is complete. Nothing is spent until the owner approves a quote (0003 #24). |

Full review: [production-readiness-review-2026-12-12.md](../design/production-readiness-review-2026-12-12.md).

## Why

- Contacts: the approved Square matching, booking reminders, de-duplication and export-on-request need the canister to read contacts, and the confidential subnet already keeps node operators out.
- Files: keeps the one-canister-per-organization isolation from 0001, and keeps the books canister's snapshots small (receipts could reach about 20 GiB by year 3).
- Backups: ICP snapshots sit on the same 7-node subnet and a controller can delete them; a copy off ICP is what makes the 24-hour recovery point real.
- Drills: staging is controlled by the CI key stored in GitHub, so real data there would be one leaked secret away from exposure.
- Monitoring: a canister below its freezing threshold stops the app, and the admin-portal alerts are not built yet.
- Security review: good reviewers book weeks ahead; asking costs nothing.

## Rejected alternatives

- vetKeys end to end for customer contacts: matching, reminders and export would become manual.
- Files inside the organization canister: slower, larger snapshots and backups. One shared files canister: isolation would rest on our code alone.
- Backups on the owner's computer only (lost with the laptop), or ICP snapshots only (lost with the subnet or a deleted canister).
- Staging with scrubbed data (scrubbing must never miss a field) or real data (reachable by the CI key).
- Checking cycles by hand.
- Waiting for Release 1 to ask for review quotes.

## Consequences

- Issues: #46 (privacy basics, blind index), #34 (offsite backups and drills), #40 (monitor key), Documents epic #11 (per-organization files canister and upload tickets). The owner contacts reviewers for quotes, or asks Claude to draft the request.
- The design doc's customer privacy, files and backup sections need refreshing to match (with #45).
- Drill runs spend a little production cycles each quarter; the owner runs them.
