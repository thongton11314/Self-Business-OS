<!-- Snapshot of the live review doc: https://claude.ai/artifact/AJHDvsSCcHQTKLoN7FHA4z (2026-12-12). Edit the live doc and refresh this copy. -->

# Business OS: pre-production review and recommendations

2026-12-12 · Claude, for the owner

## Summary

Business OS is not ready for production yet, and that is expected: the canisters are scaffolds with one `health` method, so there is no product code to slow down. The architecture choices (one canister per organization, SQLite in stable memory, running balances, chunked jobs) are sound for a 100-staff, multi-location business over 3 years. The real risks sit in the release, backup and key setup, and in a few design points that will be expensive to change once data exists.

Top items to fix before production:

1. **Add the offline backup controller.** Today one lost passkey or device locks the owner out of every canister for good.
2. **Make backups real and offsite.** Snapshots live on the same 7-node subnet and any controller can delete them. The approved RPO of 24 hours has nothing behind it yet.
3. **Never put production data in staging.** The approved "test on a copy of production" and "restore drill into staging" would hand customer and staff data to the CI key that controls staging.
4. **Harden the deploy and rollback scripts.** A hash mismatch only warns, only one snapshot is kept and overwritten, and writes can land between the snapshot and the upgrade.
5. **Pin the Internet Identity sign-in origin from day one.** Otherwise moving to a custom domain later gives every user a new identity and breaks their access.
6. **Build the performance and upgrade test harness before the first ledger code.** Instruction budgets, a synthetic 3-year dataset and upgrade tests in CI catch design mistakes while they are cheap.

Six questions need the owner (customer contact protection, where files live, offsite backups, restore drills, a monitoring key, security review quotes); they are batched in one decision issue.

## What was reviewed

The review covered the repo at `main` (commit b4df3d4), decisions 0001 to 0015, the design doc snapshot, the hosting runbook, every workflow and script, and the live staging app. No code was changed, nothing was deployed and no cycles were spent.

| Part | State today | Finding |
| --- | --- | --- |
| `directory`, `organization`, `files` canisters | Scaffold: one `health` query each, no state | Nothing to tune yet; the design is what matters |
| `frontend` | Placeholder React page, 68 KB gzipped JS, certified assets, strict CSP and caching headers | Good start; loads in about 0.6 s from the cloud runner |
| CI | fmt, clippy, unit tests, Candid file check, cargo-deny, npm audit, shellcheck, reproducible build; actions pinned by SHA | Solid. Missing: integration, upgrade, Candid compatibility and performance tests. Reproducible build is not a required check |
| Staging deploy | Auto on merge, budget guard, smoke test | Works. The $2 a month cap will not hold once SQLite, timers and test data run |
| Production deploy and rollback | Owner-run scripts with snapshot, hash check, smoke test | Gaps listed below (must fix) |
| Subnet `re2t4` | Confidential (SEV-SNP), 7 nodes, Nakamoto coefficient 3 (ICP dashboard API) | Fewer nodes than a standard subnet; a subnet stall is a real outage risk, so offsite backups matter more |
| Keys | Owner Internet Identity plus CI key on staging; backup key not added | Single point of lockout |

## Must fix before production

Each item blocks the first production deploy that holds real data. Effort: S is under a day, M is 1 to 3 days, L is a week or more.

| # | Fix | Why | Effort | Risk if skipped |
| --- | --- | --- | --- | --- |
| P1 | Add the offline backup identity as a controller of every staging and production canister | Production would have one controller. A lost passkey or a broken II link means no upgrades, no top-up control, no recovery, ever | S (owner, 15 min) | Permanent lockout |
| P2 | Offsite encrypted backups: weekly `icp canister snapshot download` of every production canister, plus a nightly app export encrypted to the owner's public key and stored off ICP | Snapshots stay on the same subnet and a controller (or an attacker with the key) can delete them. A subnet stall or a deleted canister loses everything. ICP now supports snapshot download and upload, so a restore onto a new canister is possible | M | Total data loss; RPO of 24 hours not met |
| P3 | Restore drills and pre-release tests run in an owner-only drill canister, never in staging | Decisions 0002 #6 and 0003 #21 say to test on a copy of production in staging. Staging is controlled by the CI key stored in GitHub, so a leaked GitHub secret would expose real customer and staff data | S to M | Privacy breach through CI |
| P4 | Harden `deploy-production.sh` and `rollback-production.sh` | (a) The on-chain hash check only prints a warning; it must stop and offer rollback. (b) Canisters restart after each snapshot, so writes made before the upgrade are lost on rollback; instead turn on the read-only freeze switch (0003 #22), stop all, snapshot all, upgrade, start still frozen, smoke test, then lift the freeze. (c) `--replace` overwrites the only snapshot, so a second bad deploy destroys the last good one; keep the last 3 for small canisters (ICP allows 10), and for the files canister keep one only through its own upgrade. (d) Rollback picks `.[0]`, not the snapshot of a named release | M (owner review: scripts are CODEOWNERS) | Unrecoverable bad release, silent wrong code in production |
| P5 | Upgrade safety in CI: PocketIC test that installs the last release with seeded data, upgrades to the new Wasm and checks data, timers and Candid compatibility against the last release | SQLite lives in stable memory, so data survives, but schema migrations must fit the 300B-instruction upgrade limit and timers vanish on upgrade unless re-armed. Today CI only checks the `.did` file matches the code, not that it stays compatible | M | A release that bricks the canister or breaks old clients |
| P6 | Pin the Internet Identity derivation origin to the production frontend canister URL and serve `/.well-known/ii-alternative-origins` | II gives each user a different principal per origin. If staff sign in on `icp0.io` and the app later moves to a custom domain without this, every user gets a new identity and loses their grants | S | Every account breaks on a domain change |
| P7 | Performance harness before the first ledger PR: canbench instruction benchmarks per method, a synthetic 3-year dataset (10 locations, 100 staff), and budgets enforced in CI (report queries under 1B of the 5B limit, writes under 4B of 40B) | ICP hard-stops a call that runs out of instructions. Finding a slow report after go-live means a data migration. Benchmarks published for ic-rusqlite show about 20k instructions per indexed insert, so the budget is comfortable if reports never scan journals | M | Reports that fail outright at year 2 or 3 |
| P8 | One central guard and a role-by-method authorization test matrix; treat `inspect_message` as a cost filter only | `inspect_message` runs on one replica and never for queries, so it is not a security check. Every method must check the caller's current grant itself (already the approved design; this makes it testable) | M (part of the build) | One user reads another location's data |
| P9 | Read-only monitoring and alerts: a monitor principal allowed to read canister status, and a daily GitHub Action that alerts on cycles, memory and failed jobs | Nobody watches cycles today. Production freezes when the balance falls under the 180-day freezing threshold, and the admin-portal alerts are not built yet | S | App freezes without warning |
| P10 | In-depth automated security review plus Claude's checks (decision 0018 replaced the outside reviewer in 0003 #24) | Required before staff use the app: security and code reviews against DFINITY's guidelines, the role matrix, property and fuzz tests, secret scans. No independent human eyes, so shared blind spots remain | M | Unknown authorization or key bugs in production |

## Should fix during Release 1

These shape how features are built, so each belongs in the first PR of its area rather than a cleanup later.

| # | Fix | Why | Effort | Risk if skipped |
| --- | --- | --- | --- | --- |
| S1 | Customer contact details: protect them inside the canister (role-gated fields, every view logged, keyed blind index for matching) and keep vetKeys end-to-end encryption for HR fields only | Decision 0014 encrypts customer phone and email end to end. Then the canister cannot read them, so it cannot match Square customers by phone, send booking reminders, de-duplicate or export on request. The confidential subnet already stops node operators reading them | M | Square matching and reminders cannot be built as designed |
| S2 | One files canister per organization, not one shared; written only through short-lived upload tickets from the organization canister; images compressed in the browser to about 200 KB | A shared files canister breaks the per-organization isolation that 0001 chose. Keeping files out of the organization canister keeps its snapshots small (receipts could reach about 20 GiB by year 3, books about 3 GiB) | S now (one organization), M later | Cross-tenant file leak; slow, costly snapshots |
| S3 | Certified amounts by update call at the moment of approval, not a certification tree | 0003 #13 needs verified amounts on approvals and payroll. ICP certifies only 32 bytes per canister, so certifying SQLite results needs a Merkle tree. Fetching the card by update call (about 1 to 2 s) gives a consensus-backed answer with no tree | S | Months spent on a certification layer |
| S4 | Data model for 3 years: running balances keyed by entity, unit, account and period; separate sparse rollups by business line and program; daily metrics table; composite indexes; keyset pagination; replies kept under 2 MiB | Tags multiply rows if folded into one balance key. Reports must read rollups only, never journals | M | Reports that slow down each year |
| S5 | Bounded SQLite page cache | ic-rusqlite's benchmark sets a cache that tries to hold the whole database in heap. Production caps heap at 3 GiB, so a 3 GiB database would hit the limit | S | Out-of-memory traps at scale |
| S6 | HTTPS outcall plan: non-replicated calls for Anthropic and any POST; replicated calls with a transform for bank and Square reads; paginated, cursor-based, timer-driven, idempotent by provider id | A replicated call on a 7-node subnet sends 7 identical requests: 7 paid Anthropic calls, 7 hits on Square's rate limit. Non-replicated calls trust one node, so keep them off data that becomes books | M (spike) | Outside API bills and rate limits multiplied by 7 |
| S7 | Imports in chunks: files parsed in the browser into batches under 1 MiB; canister validates and stores each batch; resume cursor; daily Square posting by timer steps | 2 MiB message cap and 40B instructions per call | M | Imports that fail on a busy month |
| S8 | Frontend budget: initial route under 250 KB gzipped, charts and maps lazy-loaded, one batched summary query per screen, TanStack Query cache persisted, optimistic updates for writes | Update calls take 1 to 2 s to finalize. Staff on phones feel every one | M | Slow-feeling app on phones |
| S9 | What-if and run-rate simulation in the browser from one summary query | A 36-month simulation is pure arithmetic: free and instant in the browser, cycles and a 2 s round trip in the canister | S | Laggy sliders and needless cycles |
| S10 | Observability: a `metrics` query (cycles, heap, stable size, row counts, per-method instruction counts, timer status, last sync per integration), structured logs with no personal data, post-deploy invariant check (trial balance sums to zero) | Without it, slowness and failed syncs are found by users | M | Silent failures |
| S11 | Make the Reproducible build job a required check; Release workflow requires a successful staging deploy of the same commit | A release can be tagged from a commit that never ran on staging | S | Untested code reaches the owner's deploy |
| S12 | Raise or restructure the staging budget: timers off or slowed in staging, cap reviewed after the first SQLite feature | Real features with timers and test data will pass $2 a month, and the guard will then skip every deploy | S | Staging stops updating mid-build |
| S13 | Maintenance page: the frontend shows a clear notice while canisters are stopped for an upgrade | The deploy stops canisters; today users would see raw errors | S | Confusing outages |
| S14 | Session length is enforced by the sign-in expiry set in the browser | The canister sees only the caller, not when the sign-in expires, so 0003 #8 is a browser-side limit: a stolen session lasts up to its length. Short lengths for Admin, HR and Owner (1 hour) keep that window small. Record this in the design doc | S (docs) | Misunderstood control |
| S15 | Privacy basics: data map, privacy notice naming Anthropic, Square and Google as processors, no personal data in audit before-and-after values (digests only), delete-on-request that redacts without breaking the 7-year books | CCPA likely does not apply below about $26M revenue or 100,000 consumers, but state breach laws do everywhere, and texting customers needs TCPA consent | M | Breach notices, consent complaints |

## Later

| # | Item | Why | Effort |
| --- | --- | --- | --- |
| L1 | Multi-approval controller (Orbit) for production upgrades | A stolen controller key can install code that copies all data out; the confidential subnet does not stop that. Two approvers close it | M |
| L2 | Short-lived CLI sign-in on the owner's laptop: re-authenticate for each deploy, dedicated browser profile | The II link for the CLI keeps a delegation on disk; malware on the laptop could use it | S |
| L3 | Directory canister creating organization canisters, with an upgrade orchestrator | Not needed until a second organization. When it comes, the directory becomes a powerful controller and the deploy script must upgrade every organization canister | L |
| L4 | Disaster recovery onto another subnet, written and drilled | `re2t4` is the only public confidential subnet. A long stall means choosing between waiting and restoring a downloaded snapshot on a regular subnet | S (plan), M (drill) |
| L5 | Audit table partitioned by month, with a hash chain | Audit events are the largest table after visits (millions over 3 years); a chain makes tampering evident | M |
| L6 | Paid code scanning (CodeQL) | Already parked in 0010 as a spending decision | S |

## Performance and scale detail

The design fits ICP's limits with room to spare if three rules hold: reads are query calls on precomputed tables, writes are one update call per user action, and long work runs in timer steps.

### Query versus update calls

- **Query calls** (one replica, not stored) answer in a few hundred milliseconds and are free to the caller. Use them for every screen, list and report.
- **Update calls** go through consensus and take about 1 to 2 seconds. Use them for every change, and for approval and payroll amounts that must be verified (S3).
- One user action is one update call. A screen that fires five updates in a row feels like 10 seconds on a phone.
- Latency on the 7-node confidential subnet has not been measured yet; the first feature spike should record query and update round trips from a phone.

### Limits that apply

| Limit | Value | Where it bites |
| --- | --- | --- |
| Instructions per update or timer step | 40B | Imports, daily posting, month-end close |
| Instructions per query | 5B | Reports, dashboards, exports |
| Instructions per upgrade | 300B | Schema migrations |
| Message size | 2 MiB | Uploads, exports, long lists |
| Heap (production setting) | 3 GiB | SQLite page cache |
| Stable memory | hundreds of GiB | Not a practical limit here |

Source: [ICP resource limits](https://docs.internetcomputer.org/references/resource-limits/).

### Expected data at year 3

Assumptions: 10 locations, 100 staff, 150 visits per location per day, daily summarized sales posting.

| Table | Rows at year 3 | Note |
| --- | --- | --- |
| Audit events | 2M to 5M | Largest table; digests, not full values |
| Customer visits | about 1.6M | From Square, one row per sale |
| Journal lines | about 300k | Sales post as daily summaries, not per sale |
| Running balances | under 220k | 3 entities x 10 units x 200 accounts x 36 periods, mostly empty |
| Time entries | about 160k |  |
| Bank lines | about 55k |  |
| Customers | about 30k |  |

That is about 2 to 3 GiB of SQLite with indexes: well inside limits, and reports stay fast because they read balances and daily metrics, never these raw tables.

### Reports, trends and what-if

- P&L, balance sheet and trends over 1 to 3 years read the running balances and the daily metrics table: a few thousand rows per report.
- Drill-downs page through journal lines with keyset pagination, never OFFSET.
- Exports (CPA package) run as chunked jobs that write to the files canister, then download in 1 MiB parts.
- What-if runs in the browser (S9).

### POS imports

Square reads run on a timer, page by page, saving a cursor after each page and skipping sale ids already stored. A busy day of about 1,500 sales across 10 locations is a few pages and well under one call's budget. File imports are parsed in the browser and sent in batches.

### Frontend

The current bundle is 68 KB gzipped. Charts (ECharts is about 300 KB gzipped) and maps load only on screens that use them. Each screen asks one summary query, and TanStack Query keeps the last answer so returning to a screen is instant.

## Cycle cost model

Production hosting should run about $25 to $55 a month in year 1 and $50 to $95 by year 3, before Claude API use. These are estimates from the runbook's prices (storage about $13.70 per GiB per year, 1T cycles about $1.35); the outcall line is the least certain and must be measured in the Square spike.

| Cost | Year 1 per month | Year 3 per month | What drives it | How to keep it down |
| --- | --- | --- | --- | --- |
| Storage: books | about $1 | about $3 | 1 to 3 GiB of SQLite | Digests in audit, not full values |
| Storage: files | about $8 | about $25 | Receipts and statements, about 7 GiB a year at 200 KB each | Compress in the browser (S2) |
| Storage: snapshots | about $4 | about $10 | 3 kept for the organization canister (1 to 3 GiB each); the files canister is snapshotted only for its own upgrade and the snapshot deleted once verified, since files are append-only and backed up offsite (3 kept files snapshots would add about $23 a month each by year 3) | Keep 3, not 10; files stay out of the organization canister |
| Compute and timers | $2 to $10 | $3 to $15 | Updates, daily posting, report queries are free to the caller | Rollups, one update per action |
| HTTPS outcalls | $10 to $30 | $10 to $40 | Square sync every 30 minutes for 10 locations, bank feeds a few times a day; replicated calls are billed per node | Sync less often outside business hours; cap response size |
| vetKeys | not measured | not measured | One key derivation per HR or contact session | Cache the key in the browser for the session |
| Claude API (0015) | $20 to $60 | grows with use | Ask and draft | Owner's monthly cap |

The 180-day freezing threshold also locks about six months of idle burn as a reserve, so the first top-up must cover that plus running costs.

## Owner decisions and issues

Six questions wait on the owner in [#32 Pre-production review decisions](https://github.com/thongton11314/Self-Business-OS/issues/32), each with a recommendation and no default:

1. Customer contact protection: readable in the canister with logged access (recommended) or vetKeys end to end.
2. Files: one files canister per organization (recommended), inside the organization canister, or shared.
3. Offsite backups: owner's computer plus an encrypted copy on the owner's cloud drive (recommended).
4. Restore drills: an owner-only drill canister (recommended), not staging.
5. A read-only monitoring key for daily cycle alerts (recommended).
6. Ask for security review quotes now (recommended). The owner later dropped the outside review for an automated one (decision 0018).

All fixes are filed under the epic [#31 Production readiness](https://github.com/thongton11314/Self-Business-OS/issues/31), milestone Release 1. Later items (L1 to L6) stay in this doc until Release 1 is close.

| Item | Issue | Waits on |
| --- | --- | --- |
| P1 Backup controller key | [#33](https://github.com/thongton11314/Self-Business-OS/issues/33) | Owner action |
| P2, P3 Offsite backups and drills | [#34](https://github.com/thongton11314/Self-Business-OS/issues/34) | #32, #33 |
| P4 Deploy and rollback scripts | [#35](https://github.com/thongton11314/Self-Business-OS/issues/35) | Owner review (CODEOWNERS) |
| P5 Upgrade and Candid tests | [#36](https://github.com/thongton11314/Self-Business-OS/issues/36) |  |
| P6 Sign-in origin | [#37](https://github.com/thongton11314/Self-Business-OS/issues/37) |  |
| P7 Benchmarks and 3-year dataset | [#38](https://github.com/thongton11314/Self-Business-OS/issues/38) |  |
| P8 Central guard and role tests | [#39](https://github.com/thongton11314/Self-Business-OS/issues/39) | #7 mockups |
| P9 Monitoring | [#40](https://github.com/thongton11314/Self-Business-OS/issues/40) | #32 |
| P10 Security review | [#48](https://github.com/thongton11314/Self-Business-OS/issues/48) | #39, decision 0018 |
| S6, S7 Outcalls and imports spike | [#41](https://github.com/thongton11314/Self-Business-OS/issues/41) |  |
| S10 Metrics and invariant checks | [#42](https://github.com/thongton11314/Self-Business-OS/issues/42) | #39 |
| S11, S12 Release gates and staging budget | [#43](https://github.com/thongton11314/Self-Business-OS/issues/43) | Owner review (CODEOWNERS) |
| S8, S9, S13 Frontend speed and maintenance notice | [#44](https://github.com/thongton11314/Self-Business-OS/issues/44) | #7 for screens |
| S3, S4, S5, S14 Design doc rules | [#45](https://github.com/thongton11314/Self-Business-OS/issues/45) |  |
| S15 Privacy basics | [#46](https://github.com/thongton11314/Self-Business-OS/issues/46) | #32 |
| S1, S2 Contacts and files | [#32](https://github.com/thongton11314/Self-Business-OS/issues/32) Q1, Q2 | Owner |

## Sources

- [ICP resource limits](https://docs.internetcomputer.org/references/resource-limits/)
- [ICP canister snapshots](https://docs.internetcomputer.org/guides/canister-management/snapshots/)
- [ic-rusqlite benchmarks](https://wasm-forge.github.io/ic-rusqlite/benchmarks.html)
- [Internet Identity alternative origins](https://docs.internetcomputer.org/building-apps/authentication/alternative-origins)
- [HTTPS outcalls](https://docs.internetcomputer.org/guides/backends/https-outcalls/)
- [SEV-enabled production subnets (DFINITY forum)](https://forum.dfinity.org/t/question-about-sev-enabled-production-subnets/74683)
- Subnet `re2t4` facts from the ICP dashboard API, read 2026-12-12
