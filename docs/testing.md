# Testing and CI

How Business OS is tested, what runs on every pull request, and what is still missing. Update this file when a test layer is added or changed.

Readiness check: 2026-12-12, after the mockups were approved ([0019](decisions/0019-release-1-mockups-approved.md)).

## Test layers

| Layer | Tool | Where | Runs in CI | State |
| --- | --- | --- | --- | --- |
| Rust unit tests | `cargo test` | `canisters/*/src` and the domain core `canisters/organization/core` (`#[cfg(test)]`, native SQLite) | Rust job | Ready |
| Candid file matches the code | unit test per canister | `candid_interface_matches_committed_file` | Rust job | Ready (`scripts/update-candid.sh` regenerates) |
| Canister integration tests | PocketIC (`pocket-ic` crate) | `tests/integration` | Rust job | Ready: install and `health` for every backend canister; the organization canister's SQLite database survives upgrades |
| Upgrade tests | PocketIC | `tests/integration/tests/canisters.rs` | Rust job | Ready: upgrade to itself, and from the last release once one exists (#36). The organization canister's schema and audit trail survive upgrades and no migration runs twice (#66) |
| Candid backward compatibility | `candid_parser` | same | Rust job | Ready: each `.did` checked against `main` where the PR branched from it (its merge base, so a PR only behind `main` passes; on the quick run and on the full run the `ready` label starts, #346, #354) and the last release; names the broken method |
| Instruction benchmarks, 3-year dataset | PocketIC plus the canister's instruction counter (`bench` feature, never released) | `canisters/organization/core/src/bench.rs` (dataset and scenarios), `tests/integration/tests/benchmarks.rs`, baseline `benchmarks/organization.md` | Benchmarks job (on `main` only, [0025](decisions/0025-full-ci-once-per-pr.md)) | Ready (#38): fails over budget (screens 1B, writes 4B, timer steps 20B), and fails if the canary scan of journal lines stays under 1B. Add a scenario for each new screen or write |
| Authorization matrix | Rust tests | `canisters/organization/core/src/matrix.rs` (every role × capability × place, expected table written by hand); `guard` tests in the canister (every Candid method declared and wrapped); PocketIC `tests/organization_access.rs` | Rust job | Ready (#39). Add each new capability to the table and each new method to `guard::METHODS` |
| Hostile input (property and fuzz) | Rust tests with a seeded generator (same cases every run, so a failure reproduces) | `bos_core::hostile`: outside services' replies (Plaid, SimpleFIN, Square, Claude) as random, cut and mutated JSON; text the app parses (dates, amounts, keys); journals built to break the books (negative, two-sided, huge, another company's accounts), with the books balanced after each and every account back to zero after reversals. `bank::tests::hostile_import_batches_are_refused_whole` (size and value limits, nothing stored from a refused batch). `organization::hostile_candid`: mutated and random Candid arguments with the macro's skipping quota, and numbers past `i64` refused at the edge | Rust job | Ready (#48). Add a parser or an input type here when it takes outside data |
| Outcalls and sync | Rust tests | `outcall.rs` (transform, caps, request shape), `bos_core::sync` (resume, leases, replays); staging probe in `health` | Rust job | Ready (#41). Calls themselves run only on ICP; PocketIC tests mock them |
| Integrations and email | Rust tests, PocketIC with mocked outcalls | `bos_core::integrations` and `bos_core::email` (key never returned or logged, staff denied, retries); `tests/integrations.rs` (connect, timer sends, Test connection error, upgrade) | Rust job | Ready (#70) |
| Invitations | Rust tests, PocketIC, component tests | `bos_core::invitations` (redeem once, delegation, expiry, approval, rate limit, origin check); `tests/invitations.rs`; `InvitationsPage.test.tsx` (QR screen), `JoinPage.test.tsx` | Rust and Frontend jobs | Ready (#71) |
| Frontend unit and component tests | Vitest, Testing Library, jsdom | `frontend/src/**/*.test.ts(x)`; bindings are generated from the `.did` files before each run (`npm run bindings`) | Frontend job | Ready |
| Frontend lint, format, coverage, bundle size | oxlint (TypeScript, React and hooks, jsx-a11y and Vitest rules; config `frontend/.oxlintrc.json`), Prettier (print width 200), Vitest v8 coverage, `cargo llvm-cov`, `frontend/scripts/bundle-report.mjs` | `frontend/src` (generated bindings skipped); Prettier checks only the files a branch changes (`npm run format:check`), so old files are formatted as they are touched | Frontend job (lint also in CI quick); coverage of Rust unit tests in the Rust job | Ready (#52): lint errors and unformatted changed files fail the job and name the file. The job summary shows Rust and frontend coverage and the gzipped first-load and total bundle size. No coverage threshold yet. The first page load must stay under 250 KB gzipped (#44): the job fails over it, and each screen loads on first visit from `frontend/src/pages/lazy.ts`. The generated organization client loads after sign-in, not with the sign-in page (#359): code that loads with the app shell (menus, roles, session, Shell) imports Candid enums from `bindings/organization/enums` (split out by `frontend/scripts/split-enums.mjs` in `npm run bindings`) and only types from `organization` |
| End-to-end browser tests, accessibility | Playwright, axe (`@axe-core/playwright`) | `frontend/e2e/*.spec.ts`; `frontend/e2e/replica.mjs` starts a local replica (`tests/integration/src/bin/e2e_replica.rs`, PocketIC live mode with the organization canister and a test owner), builds the app with the test sign-in (`VITE_E2E=1`, `src/auth/e2e.ts`) and serves it with `/api` proxied to the replica | Rust job, after the integration tests (reuses their Wasm); `npm run check-no-e2e` in the Frontend job checks that a normal build has no test sign-in | Ready (#51): sign in and see Home on a phone and a desktop; each visited screen fails on serious or critical axe issues and names the rule and element. Add one flow per Release 1 area as it lands. The staging smoke run after each deploy is #188 |
| Real-world scenario | PocketIC, seeded generator | `tests/integration/src/scenario/` (cast, daily run, drivers), `tests/integration/tests/scenario.rs`; `e2e_replica --scenario` (`E2E_SCENARIO=1`) opens the browser tests on it. See [scenario.md](scenario.md) | Rust job (about 3 minutes) | Ready (#430): a quarter for 3 companies and 23 people through the public methods; checks balances by account, P&L revenue, invariants, scoping and Home per role; counts pinned. Extend it with each new flow; the staging run is #431 |
| Real-world scenario, staging way | PocketIC that never jumps its clock; icp-cli over HTTP | `tests/integration/tests/scenario_live.rs` (both stages, every check and the invariants, real per-person call limits); `tests/integration/tests/scenario_net.rs` (setup through icp-cli against live mode, ignored: needs `ICP_BIN`); `scenario_staging` binary. See [scenario.md](scenario.md#on-staging-431) | Rust job (about 2 minutes); `scenario_net` by hand before a staging run | Ready (#431): the staging run is the manual **Scenario on staging** workflow |
| Staging smoke test | `scripts/smoke-test.sh` | after each staging deploy | Deploy staging | Ready: `health` on every backend canister, read as a query (`--query`): as a paid update only controllers may call it (#463) |
| Load test, 500 people | PocketIC plus the canister's `metrics` (update calls by method with instructions) and cycle balance | `tests/integration/tests/load.rs`, results in `benchmarks/load-test.md` | No: run on demand, before and after a cost change ([icp-playbook.md](icp-playbook.md#5-measuring-cost)) | Ready (#446): a 10-location business works a day (sign in, Tasks, clock in and out, claims filed and approved, managers' queues), then 24 hours of timers; fails if any call errors. `LOAD_WASM` compares another build |
| Cycle costs | PocketIC cycle balance | `tests/integration/tests/cycles.rs`: backend canisters burn nothing while idle (catches runaway timers, #151); each upgrade under its budget (organization 30B, measured ~14B) | Rust job | Ready (#155). Numbers and incidents in [hosting-incidents.md](hosting-incidents.md) |
| Security | cargo-deny, npm audit, shellcheck | `scripts/test-production-scripts.sh` runs the owner's deploy and rollback scripts against a fake icp-cli (`scripts/testing/fake-icp`, canister state in files): first install, upgrade, hash mismatch, two bad deploys in a row, snapshot pruning, a canister that won't stop, an interrupted upgrade re-run, rollback by release; the weekly backup (frozen snapshots, resumed download, manifest, age-encrypted offsite copy) and the restore drill (owner and backup key only, never staging, deleted after, a damaged backup refused); the nightly export (saved byte for byte from Candid text, opens only with the key, an interrupted run saves nothing, the newest kept); the staging drill (same-Wasm upgrade, rollback to its snapshots, snapshots deleted, export skipped without a key, a failed drill cleaning up, leftover snapshots deleted). The real run is the manual Staging drill workflow on staging (#244) | Security job | Ready (#35, #34, #227, #244) |
| Reproducible build | pinned Docker image | `scripts/reproducible-build.sh` | Reproducible build job (on `main` only, [0025](decisions/0025-full-ci-once-per-pr.md)) | Runs, but not a required check yet (#43). Image cached between runs, skipped on docs-only changes ([CI minutes](#ci-minutes)) |

## Running locally

```sh
cargo test --workspace --exclude integration-tests
cargo build --workspace --exclude organization --exclude bos-core --exclude integration-tests --target wasm32-unknown-unknown --release --locked
scripts/install-wasi-sdk.sh ~/.cache/wasi-sdk && cargo install wasi2ic --version 0.2.16 --locked   # once
WASI_SDK_PATH=~/.cache/wasi-sdk scripts/build-organization.sh   # SQLite canister: wasm32-wasip1 plus wasi2ic
cargo test -p integration-tests --locked     # downloads the PocketIC server on first run
(cd frontend && npm ci && npm test)
(cd frontend && npm run lint && npm run format:check && npm run coverage && npm run build && npm run bundle-report)
cargo build -p integration-tests --bin e2e_replica && (cd frontend && npx playwright install chromium && npm run e2e)   # browser tests; needs the organization Wasm built
cargo llvm-cov --workspace --exclude integration-tests --summary-only   # needs cargo-llvm-cov and llvm-tools-preview
```

The organization canister embeds SQLite, so it builds for `wasm32-wasip1` with the pinned WASI SDK and `wasi2ic` (#65); unit tests use the same SQLite natively.

Optional inputs for the integration tests (CI sets them with `scripts/test-baselines.sh`): `PREVIOUS_RELEASE_WASM_DIR` (Wasm from the last release) and `CANDID_BASELINE_DIR` (folders of `.did` files to stay compatible with).

## Rules for feature PRs

- Every new canister method gets a unit test for its rules and an integration test through PocketIC.
- Anything kept across upgrades gets a line in the upgrade test: seed it, upgrade, check it survived. Timers are re-armed in `post_upgrade` and the test checks that.
- A Candid change that breaks old clients fails CI. If it is intended, the PR says why and the owner approves (CLAUDE.md, definition of done). Adding a case to a variant that an existing method returns (a new node kind, task kind or alert kind) is such a break: `icp deploy` refuses it on staging too. Prefer a new method or a new optional field, or ask the owner first (#346).
- No real personal data in fixtures: generated names only.
- Integration tests run many calls at one PocketIC time, so `install` and `upgrade` raise the organization canister's per-person limits (`relax_call_limits`, #453). A test that installs a canister another way calls it too; `tests/call_limits.rs` tests the real limits.

## Required checks on `main`

Branch protection requires Rust, Frontend, Security and Metadata (the first three come from the full CI run a PR gets once labeled `ready`, see [CI minutes](#ci-minutes)), with linear history and resolved conversations. Metadata's rules are in `scripts/check-pr-metadata.sh` (run it before pushing; CI runs the base branch's copy and waits up to 60 s for the type label that lands just after a PR opens). One rule checks that a new organization migration takes the next free number on the base branch, so parallel threads find a clash before their final run (#161); another fails a PR whose added lines include merge-conflict markers (`<<<<<<<`, a bare `=======`, `>>>>>>>`; #488). `scripts/test-check-pr-metadata.sh` tests both in the Security job. Reproducible build runs on `main` only ([0025](decisions/0025-full-ci-once-per-pr.md)); instead of a required PR check, the Release workflow refuses a commit unless CI passed on `main` with Reproducible build and staging deployed it, and the release build's hashes must equal the ones staging runs (`scripts/release-gate.sh`, #43).

## CI minutes

**When CI runs ([0025](decisions/0025-full-ci-once-per-pr.md), #164).** Each push to a PR runs one quick job, `CI quick / Quick`: `cargo fmt --check`, clippy, unit tests, frontend typecheck and tests. It is not required. When the PR is done, add the `ready` label: `CI quick / Start full checks` dispatches the full `CI` workflow on the PR branch (Rust with PocketIC integration, upgrade, Candid and cycle tests; Frontend; Security). Each later push while the label stays runs it again. Until it runs, the required checks show "Expected" and the PR can't merge. On `main`, after each merge, CI runs Rust again (every PocketIC integration and upgrade test, then the browser tests on a local replica, with a screenshot of each test in the `screenshots-<sha>` artifact), Benchmarks and Reproducible build. That is the post-merge validation that replaces deploying staging on every merge ([0052](decisions/0052-staging-deploys-for-big-updates.md), #439); Rust on `main` also saves the build cache PR branches read. Benchmarks and Reproducible build never run on PRs, so a budget miss or build mismatch appears after merge; the up-to-date rule on `main` means the merged tree is the one the full run passed. Before adding `ready` to a canister change, run `cargo test -p integration-tests --locked` locally. Dependabot PRs can't dispatch (read-only token): run `gh api -X POST repos/thongton11314/Self-Business-OS/actions/workflows/ci.yml/dispatches -f ref=<branch>`. A day after #139 (1,234 billed minutes, 947 of them CI: 37 full PR runs, 14 full `main` runs) this cuts CI roughly in half.

The repo is private, so every job bills GitHub Actions minutes, rounded up to the minute per job (#139). Measured over 30 hours of busy work on 2026-12-11 to 13: about 4,600 billed minutes. The free plan includes 2,000 a month.

| Source | Billed min | What we did |
| --- | --- | --- |
| Reproducible build | 1,102 | ~13 of ~16 min was rebuilding the pinned image. CI now caches the image (`docker save`, zstd) under the same input hash as its tag; only `main` writes the cache. `REUSE_BUILD_IMAGE=1` tells `scripts/build-image.sh` to use a loaded image with that tag. Both builds and the hash compare still run |
| Codespaces prebuilds | 1,027 | Repo setting, not a workflow: a ~23 min prebuild on every push to `main`. Removed by the owner ([0023](decisions/0023-no-automatic-copilot-review.md)) |
| Issue triage | 461 | Skips events that can't change its answer: title or body edits, and labels other than `type:`, `area:`, `epic`, `needs-owner`, `needs-triage`. Bursts per issue collapse to the latest event |
| Project board | 331 | Skips events the script already ignored: other labels, PR edits without a body change, reviews that only comment |
| Rust, Benchmarks | 599 | Skipped when a change is docs only (below) |
| Copilot code review | 251 | Re-reviewed every push. Automatic review removed by the owner ([0023](decisions/0023-no-automatic-copilot-review.md)) |
| Deploy staging, Security, Frontend, Metadata, Label PR | 854 | Unchanged |

**Docs-only changes.** The `Changes` job in CI lists the changed files (a PR branch against its merge-base with `main`; a push against `before`). If every file is under `docs/`, or is `README.md`, `CLAUDE.md`, an issue or PR template or `.github/copilot-instructions.md`, then Rust, Benchmarks and Reproducible build are skipped. A skipped required job reports as passed, so the skip only happens on a positive answer: if `Changes` fails or can't tell, every job runs. Other `.md` files are not docs (tests read `benchmarks/organization.md`). Frontend, Security, Metadata, the push CI on `main` and the staging deploy run as before.

**Faster PR runs ([0074](decisions/0074-faster-ci-and-merges.md), #557).** Measured on 2026-12-16 (run 49735050671) the Rust job took about 20 minutes, 11 of them PocketIC tests run one file after another. Now:

- The integration, upgrade and Candid tests run with `cargo nextest run -p integration-tests --profile ci`: each test in its own process, one per core, longest first (`.config/nextest.toml`), every failure reported. `cargo test -p integration-tests` still runs the same tests locally. A test must not depend on another test running in the same process.
- On a PR, `Changes` also works out `backend`. It is `false` only when every changed file (listed with `--no-renames`) is docs or under `frontend/`. Then Rust skips format, lint, the unit tests, the baselines and the PocketIC tests, but still builds the canister Wasm and runs the browser tests on a local replica, and says so in the job summary. Anything else, any error, `main` and the weekly run: every step.
- Every Monday at 09:23 UTC a scheduled run repeats the Rust job on `main` without the build cache (its own concurrency group, so it never cancels the post-merge run). Deploy staging and the release gate only look at `push` runs, so it doesn't trigger either.
- Done rows for `docs/STATUS.md` go in their own files under `docs/status/` (see its README); `scripts/status-fold.sh` folds them in, and Security runs its tests and `--check`.

Considered and not done, because they would move a check to after the merge or the gain is small: benchmarks only on `main`, skipping CI on draft PRs, skipping the Rust job outright for frontend changes (the browser tests run in it; 0074 skips only its backend steps), Rust-only path filters (the frontend bindings come from the `.did` files and the reproducible build includes the frontend), caching the WASI SDK (its install takes about 6 s).

## Schema migrations

The organization canister's tables are created by numbered migrations in `canisters/organization/core/src/migrations/`, applied in `init` and `post_upgrade` (`bos_core::migrate`). Never edit or reorder a released migration; add the next number. Each migration must stay far below the 300B-instruction upgrade limit; big data rewrites run as timer jobs. A failed migration traps, and ICP keeps the old code and data.

## Benchmarks

`bos_core::bench` builds a synthetic organization the size of year three (10 locations, 100 staff, 100,000 journals with 300,000 lines, 2,000,000 audit events, 8,000 customers with 200,000 sales) from a fixed seed, in steps that each fit one update call. The canister's `bench` feature (CI only; the Candid file and release builds don't have it) seeds it and measures each scenario with `performance_counter`. Counts are deterministic, so a change in the table is a real change.

```sh
CARGO_TARGET_DIR=target/bench ORGANIZATION_FEATURES=bench scripts/build-organization.sh
cargo test -p integration-tests --test benchmarks --release -- --ignored --nocapture
UPDATE_BENCHMARKS=1 cargo test ...   # same command; rewrites benchmarks/organization.md
```

Each scenario runs inside an update transaction with the call's guard, so the numbers include the fixed cost of a call (the `noop` row, a few million instructions). Until #446 every row also counted the benchmark's own dataset lookup (~53M to ~90M), and `noop` read ~0.1B; that was misread as a per-call floor ([icp-playbook.md](icp-playbook.md#4-the-fixed-cost-of-a-call)). The lookup now runs outside the measured part (`bench::prepare`). The loyalty refresh (#94) is the first timer-step scenario (20B). Point-of-sale customers (8,000) and sales (200,000) joined the dataset with the loyalty scenarios (#94).
