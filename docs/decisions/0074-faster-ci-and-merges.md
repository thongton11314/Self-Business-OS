# 0074. Faster CI checks and fewer merge conflicts

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread ("Go ahead if not affect any", on the plan to skip the Rust check for screen, text and docs-only PRs, cache the build and stop every PR editing the shared status file), for issue #557
- Amends [0025](0025-full-ci-once-per-pr.md) (what the full run does on a PR); keeps [0052](0052-staging-deploys-for-big-updates.md) (full run on `main` after every merge)

## Decision

- **PocketIC tests run on three runners at once.** The integration, upgrade and Candid tests moved out of the Rust job into a `PocketIC tests` job with three shards: the two long scenarios, and the other tests dealt out in turn to two runners (cargo-nextest `--partition slice`, pinned, `cargo install --locked`). Each shard builds the Wasm from the cache. The required `Rust` check is now a small job that passes only when the build job (format, lint, unit, Wasm, browser tests) and every shard passed. Same tests and assertions; `cargo test -p integration-tests` still works locally. The repo is public, so the extra runners cost no Actions minutes.
- **Frontend and docs-only PRs skip the backend steps.** When every file a PR changes is docs or under `frontend/`, the required `Rust` job still runs and still builds the canister Wasm and runs the browser tests on a local replica, but skips format, lint, unit tests and the PocketIC tests. Any other file (canisters, `.did`, `tests/`, Cargo files, `build/`, `scripts/`, workflows, root config) runs every step. The file list uses `--no-renames`, and any doubt or error runs everything.
- **`main` runs every step after every merge**, whatever changed, as before.
- **Weekly clean run.** Every Monday CI runs the Rust job on `main` without the build cache, so a stale cache can't hide a broken build. It has its own concurrency group, so it doesn't cancel the post-merge run.
- **Done rows in their own files.** A PR that finishes something adds `docs/status/YYYY-MM-DD-<issue>-<slug>.md` holding its row of the Done table instead of appending to the table in `docs/STATUS.md`. `scripts/status-fold.sh` folds them into the table and deletes them; the Security job checks the files are well formed. The repo is still the memory: STATUS plus `docs/status/` is the whole state.

## Why

Measured on 2026-12-16 (run 49735050671): the required Rust job took about 20 minutes per PR. The PocketIC tests were 11 of those minutes because cargo runs the 40 test files one after another (scenario 124 s, scenario_live 84 s, money_in 40 s, most others 5 to 25 s). The same 20 minutes ran for PRs that only change screens or text, and again for every `ready` PR each time `main` moved (branch protection requires up to date). 43 of the last 50 commits edited `docs/STATUS.md`, nearly all by appending to the Done table, so most PRs needed a hand-resolved conflict before they could rerun. The build cache was already in place (#139), so caching alone wouldn't help.

## Rejected alternatives

- Drop the "branch up to date" rule or use a merge queue: the rule is what makes the merged tree the tested tree, and merge queues aren't offered for this personal-account repo. Unchanged.
- Skip Rust entirely for frontend PRs: the browser tests live in the Rust job and need the Wasm; skipping them would let a screen break merge.
- Run the tests in parallel on one runner only: tried on this branch first. PocketIC is CPU-bound, so four at a time on four cores slowed each test about 3 times (scenario 124 s to 352 s) and the step only went from 11.3 to 9.1 minutes.
- Split the translation catalogs per area now: it would conflict with every PR in flight. Later issue.
- A union merge driver for STATUS.md: GitHub's own merges ignore it, and table rows can interleave.

## Consequences

- A frontend PR that breaks a Rust unit test can't do so without touching Rust files, so nothing is lost; if `Changes` misjudges, `main` runs everything after the merge and the next PR fixes it.
- Up to three more jobs run per full CI run (Actions allows 20 at a time on this plan), so when several PRs are `ready` at once some jobs may queue briefly.
- Tests must not rely on running in the same process as other tests (each nextest test is its own process). The `START` mutex in `tests/integration/src/lib.rs` still covers tests within one file; the pocket-ic crate already waits across processes for the first server download.
- Sessions read `docs/status/` alongside STATUS.md; fold the files in now and then (any PR can run `scripts/status-fold.sh`).
- Files: `.github/workflows/ci.yml`, `.config/nextest.toml`, `scripts/status-fold.sh`, `scripts/test-status-fold.sh`, `docs/status/`, `docs/testing.md`, `CLAUDE.md`, `.github/copilot-instructions.md`, `.github/pull_request_template.md`.
