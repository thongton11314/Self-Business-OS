# Building on ICP: a playbook

What Business OS learned about cost, speed and testing on the Internet Computer, written so it works for the next project too. Project-specific numbers are marked as ours; the rules hold for any Rust canister app. Update this file when a measurement or a price changes.

Last checked: 2026-12-15. Prices: [ICP cycle costs](https://docs.internetcomputer.org/references/cycle-costs/) (as of May 2026: 1T cycles = 1 XDR, about $1.37).

## 1. What costs cycles

| What | Price on a 13-node subnet | Notes |
|---|---|---|
| Update call | 5M base fee, plus 1 cycle per instruction | Plus 1.2M and 2,000 per byte for each ingress message |
| Query call | Free | Answered by one replica, not by consensus |
| Storage | ~823B per GiB per month (~$1.12) | Wasm, heap and stable memory all count |
| Inter-canister call | 260K plus 1,000 per byte | |
| HTTPS outcall | Depends on size and node count; ours measured ~38M replicated, ~9M non-replicated | [outcalls-spike.md](design/outcalls-spike.md) |
| Upgrade or deploy | All the instructions `pre_upgrade`, `post_upgrade` and migrations use, plus the Wasm and asset upload | Ours: ~14B in PocketIC; 30 to 60B on staging for the organization canister, ~12B for the frontend's ~30 MB of assets |
| Idle | Storage, and any timers | Timers are the usual surprise: one that re-armed every round cost us ~1.2T overnight (#151) |

**How prices scale with the subnet.** Standard subnets cost `n / 13` of the list price (a 34-node fiduciary subnet is ~2.6×). SEV (confidential, AMD SEV-SNP) subnets scale by `n / 7` instead, so **a 7-node confidential subnet costs the same per operation as a 13-node standard one**. Moving off the confidential subnet would not lower the per-call price; it was kept for security ([0060](decisions/0060-stay-on-confidential-subnet.md)).

**Reserve is not spend.** The freezing threshold holds back a number of days of idle cost (ours: staging 30, production 180), and an upgrade must be able to prepay its instruction limit. Keep a few hundred billion cycles above the reserve.

## 2. Where our cycles actually went

Measured, in order of size (ours, December 2026):

1. **Deploys.** ~30 to 60B per organization upgrade plus ~12B per frontend upload. One deploy per merged PR burned ~0.6 to 0.9T a day on staging, three quarters of all spend. Fix: deploy on request or every 20 merges, validate each merge on a local replica ([0052](decisions/0052-staging-deploys-for-big-updates.md)).
2. **Runaway timers.** A queued email retried every round: ~1.2T overnight (#151). Fix: a timer never re-arms itself while it has nothing to do; CI checks idle burn (`tests/integration/tests/cycles.rs`).
3. **Calls by people.** Small. The 500-person load test ([benchmarks/load-test.md](../benchmarks/load-test.md)): a full working day for 500 people is ~1,650 update calls and ~34B cycles (~$0.05), about $1 a month for 22 working days. Background timers for the same business: ~7.7B a day (~$0.30 a month).

So: watch deploys and timers first; per-call cost matters only at much larger scale.

## 3. Query calls and update calls

- **Queries are free and fast** (~200 ms), but one replica answers and the answer isn't certified. A faulty or malicious replica could show a wrong number.
- **Updates go through consensus** (~1 to 2 s on a fiduciary or confidential subnet) and cost cycles, but the answer is trustworthy.
- **Rule we use:** a screen's data is a query unless it is an amount someone approves on, or a read that must be logged (contact details, pay). Those are updates ([design doc](design/business-os-design.md), threat 7: verified amounts). The alternative, certified data, needs a Merkle tree over the data, which is hard over SQLite.
- **Show by query, check at approval** ([0079](decisions/0079-home-and-tasks-as-free-queries.md)): Home and the Tasks inbox are queries; approving from Tasks sends the card's text as shown and the update refuses it if the canister's copy differs. A wrong number from one replica can be seen but never approved. Ours: Tasks was ~16M cycles a load and Home ~35M, about a quarter of what people's calls cost in the load test.
- **Product rule from the owner:** don't change how a screen behaves just to save cycles. People come first; cost work must be invisible to them.
- A query's heap changes are thrown away, so a query can't record anything (no audit row, no counter).
- `inspect_message` runs on one replica, only for ingress updates (never queries, never inter-canister calls). Use it as a cheap filter to drop calls from strangers, never as the security check.

## 4. The fixed cost of a call

Each update call in our SQLite canister pays a few million instructions before and around its real work (measured with `performance_counter` on the 3-year dataset, #446):

| Step | Instructions |
|---|---:|
| Entry: Candid decoding and CDK glue, before the method body runs | ~1.0 to 1.2M |
| Turning the caller's principal into text | ~1M the first time in a call |
| First SQL statement in a call | ~0.3 to 0.5M |
| Freeze check | ~0.15M |
| Opening the database | 0: opened once at install or upgrade and kept in the heap |

Two findings worth carrying to the next project:

- **The database is not set up per call.** A thread-local connection opened in `init`/`post_upgrade` lives in the heap across messages, and SQLite's page cache showed zero misses between calls. Don't re-open or re-configure per call.
- **The first pass over data in a call costs 3 to 5 times a second pass**, even with zero cache misses (the Tasks inbox: ~6M the first time in a call, ~1.8M straight after). Our best explanation is the replica's per-message memory accounting, not our code. It means a call that touches less memory costs less, and that a micro-benchmark run twice in one message under-reports.
- **Measure the right thing.** Our first benchmark's `noop` read ~0.1B instructions and was taken as a per-call floor. It was the benchmark's own setup query (~53M) counted inside the scenario. Keep harness work outside the measured region and sanity-check a "floor" with a stage-by-stage probe.

## 5. Measuring cost

Three tools, cheapest first, all free because they run on a local replica:

1. **Benchmarks** (`benchmarks/organization.md`, [testing.md](testing.md#benchmarks)): instructions per screen and write on a 3-year dataset, with budgets (screens 1B, writes 4B, timer steps 20B) and a canary that must stay slow. Run on `main`.
2. **Load test** (`tests/integration/tests/load.rs`): 500 people work a day, then 24 hours of timers. Reports update calls by method from the canister's own `metrics` and the cycles burned. Run before and after any cost change:
   ```sh
   WASI_SDK_PATH=~/.cache/wasi-sdk scripts/build-organization.sh
   cargo test -p integration-tests --test load --release -- --ignored --nocapture
   LOAD_WASM=/tmp/before.wasm cargo test ...   # compare another build
   UPDATE_LOAD_TEST=1 cargo test ...           # rewrite benchmarks/load-test.md
   ```
   First results (#446): before, 12.30M instructions per update call on average and 33.6B cycles for the day; after reading app addresses only when a link is checked, 12.15M (1% less). The rest of a call's fixed cost (section 4) is Candid decoding, the caller's identity and the replica's memory accounting, which code changes here barely move.
3. **Cycle tests** (`tests/integration/tests/cycles.rs`, in CI): idle burn and upgrade cost under a limit.

**Reading the numbers.** PocketIC charges like a 13-node subnet, which is also our 7-node confidential subnet's price. Cycles for an update ≈ 5M + instructions + ingress bytes. On the real subnet, check with the cycles monitor (every 6 hours) and the canister's `metrics` query (update calls by method with instructions, since the last upgrade). Our staging deploys cost 2 to 4 times the PocketIC upgrade estimate, because staging has real data and more migrations to run; measure on the real subnet early in any project.

## 6. Building a low-cost dapp

A checklist for the next project:

- **Reads as queries**, except amounts people approve on and reads that must be logged (section 3); where an approval can re-check the amount shown, the list can be a query too. Keep the screen the same either way.
- **No per-call setup.** Open databases, parse config and build caches in `init` and `post_upgrade`, keep them in the heap. Read anything that can change after install (environment variables set by the deploy tool) only when it's needed, not on every call.
- **Touch less memory per call.** Index every lookup a screen makes; page lists by key, not offset; keep running totals and daily rollups instead of summing journal lines on each view.
- **Batch writes.** One update that saves a whole form or a whole import chunk, not one call per field or row. Each update pays the 5M base fee and the fixed cost above.
- **Timers that sleep.** A timer re-arms only when it has work; long jobs run in bounded steps; CI checks idle burn.
- **Deploy less.** Validate every merge on a local replica; deploy to the real subnet for big updates. A deploy costs more than a busy day of users.
- **Small Wasm and small assets.** Upload cost scales with size; strip debug info, compress, load each screen's code on first visit.
- **No giant functions.** The IC refuses a module with any function over 1,000,000 complexity (`CanisterInvalidWasm`). The Candid builder from `export_candid!()` grew past it at about 470 methods, so the organization canister compiles it only for native builds (the `.did` test uses it; the deployed module gets `candid:service` from the committed `.did`), which also saves ~480 KB (#591, #595; finding the culprit: [testing.md](testing.md)). Split any big `json!` or match the same way.
- **Subnet choice by need, not price.** By the price list a 7-node confidential subnet costs the same per operation as a 13-node standard one, and a 34-node fiduciary subnet ~2.6×. Put canisters that hold private data on a confidential subnet; a public website or file canister can go on a standard subnet for capacity, but don't expect it to be cheaper. Moving canisters is the owner's call.
- **Measure on the real subnet early.** PocketIC is close for instructions but not for deploys on real data.
- **Know the hybrid option** (below) before volume or AI features grow.

## 7. ICP and a cloud together (future direction)

For scale beyond one business, or for heavy AI and reporting, let each side do what it's best at ([0061](decisions/0061-hybrid-icp-and-cloud-later.md)):

- **ICP keeps the records that must be trusted:** money movements, approvals, clock-ins, role and ownership changes, the audit log.
- **A cloud service handles volume:** dashboards, reports and search from a read copy, file storage, email, AI and analytics.
- **They connect** by ICP sending each new record out as a signed event; the cloud's copy can be checked against ICP and rebuilt from it.
- **Trade-off:** two systems to run, and the cloud copy must meet the same privacy rules as the confidential subnet. For one business today, ICP-only is simpler.

## 8. Testing without spending cycles

- PocketIC runs install, upgrade (to itself and from the last release), Candid compatibility, cycle limits and the browser tests on every PR ([testing.md](testing.md)).
- After each merge, `main` is validated the same way, on a local replica, without deploying ([0052](decisions/0052-staging-deploys-for-big-updates.md)).
- Production is deployed only by the owner, with snapshots and a rollback ([hosting-runbook.md](hosting-runbook.md)).
- SQLite in a canister: build for `wasm32-wasip1` with the WASI SDK, then `wasi2ic` swaps WASI imports for `ic-wasi-polyfill`; the database file lives in its own stable-memory region and survives upgrades without copying. Set `journal_mode=PERSIST`, `synchronous=OFF`, `locking_mode=EXCLUSIVE`, `temp_store=MEMORY` and a bounded page cache: each ICP message is atomic, so SQLite needs no fsync or locks.

## 9. Wasm limits

The IC refuses to install or upgrade a module that breaks any of these (`CanisterInvalidWasm`), so a canister that keeps growing hits a wall, not a bill. `tests/integration/tests/wasm_limits.rs` checks every backend canister on each PR and fails at about 90% (#615).

| Limit (IC) | Organization canister, 2026-12-16 (PR 604, `opt-level = "z"`) | Our test fails over |
|---|---|---|
| Code section 12 MiB | 8.2 MB (65%); 10.0 MB (79%) with `"s"` | 11 MiB |
| One function: complexity 1,000,000 | largest 34 KB (~90K complexity) | 200,000 bytes |
| 50,000 functions | 32,290 | 45,000 |
| 1,000 exported methods | 475 | 900 |
| Method names, 20,000 characters in all | 7,496 | 18,000 |
| Public metadata 1 MiB (`candid:service` is the `.did`) | 189 KB | 900 KiB |

What the code section is made of (name section build, before `"z"`): endpoint glue in `organization` ~4.1 MB, of which ~3.2 MB is Candid encoding and decoding of the API types; business logic in `bos-core` ~3.5 MB; SQLite ~0.6 MB; constant data ~0.9 MB. Each endpoint adds about 20 KB, so a typical feature of 5 to 10 endpoints adds 100 to 200 KB.

Levers, measured on the organization canister (PR 604):

| Lever | Code section | Cost |
|---|---|---|
| `opt-level = "s"` (before #615) | 10.0 MB | |
| `opt-level = "z"` (now) | 8.2 MB (-18%); whole module 11.0 to 9.2 MB, gzipped 2.85 to 2.40 MB | Benchmarks: median +0.7% instructions, +3% at most; load test: +2.4% per update call, +1.4% cycles a day (~$0.0007) |
| `wasm-opt -Oz` after `"z"` | 7.2 MB (-12% more) | Changes `scripts/` and the reproducible build; inlining grows the largest function to ~118 KB; gzipped module grows (2.4 to 2.9 MB), so uploads cost more. Held in reserve |
| `ic-wasm shrink` | no change (already stripped) | |
| No `export_candid!()` in the Wasm (PR 604) | -0.48 MB, and removes the one 388 KB function | Nothing: `candid:service` comes from the committed `.did` |
| Split the canister | Each part starts small | An owner decision; see below |

What a split costs. Running cost is small: creating a canister ~500B cycles (~$0.70), idle storage of a 10 MB module a few cents a month, its own freezing reserve (parked, not spent), and ~260K cycles plus 1,000 a byte per call between canisters, which is small next to the 5M base fee of the user's call. The real cost is the work and the risk: the organization canister is one SQLite database, so splitting by area means approvals that touch the ledger, tasks and audit trail stop being one atomic message, Home and Reports join across canisters by inter-canister update calls (slower, and no longer free queries), and the access guard, audit trail, migrations and backups have to run in both. Weeks of work, and every deploy then upgrades two canisters in step.
