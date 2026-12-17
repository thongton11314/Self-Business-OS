# 0086. Merge train and time-stamped migrations

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project thread: "Go ahead if this improve performance and reliable" on the plan to queue merges and name migrations by date and time, then "Our own merge train" on the decision card, after GitHub's merge queue turned out to need an organization-owned repo; for issue #662
- Amends [0025](0025-full-ci-once-per-pr.md) (how a ready PR gets merged) and [0052](0052-staging-deploys-for-big-updates.md) (a CI run dispatched on `main` counts as the post-merge run)

## Decision

- **Merge train.** A ready PR gets the `queue` label. `.github/workflows/merge-train.yml` runs `scripts/merge-train.sh` (from `main` only) when a PR is queued, when CI or the Metadata check finishes, every 15 minutes and by hand. It takes the oldest queued PR and does one step: a conflict or a failed required check takes it off the queue with a comment; behind `main`, it updates the branch and starts CI and the Metadata check on the new head; up to date with Rust, Frontend, Security and Metadata green on that exact head, it squash-merges pinned to that head and starts CI on `main`, then moves to the next PR. Branch protection is unchanged, including "up to date", so the train can't merge anything it forbids.
- **A CI run dispatched on `main` is a post-merge run.** The train merges with GITHUB_TOKEN, and GitHub starts no push run for that, so it dispatches CI on `main`. CI treats a dispatch on `main` exactly like a push (every job, Benchmarks, Reproducible build, screenshots, cache saves). Deploy staging's merge count and the release gate accept either.
- **Time-stamped migrations.** New organization migrations are `YYYYMMDDHHMM_slug.sql` in UTC (`scripts/migration-stamp.sh slug` makes one). `build.rs` builds the list from the folder, so adding a migration edits nothing else. 0001 to 0106 keep their names and versions. Migrations apply in one fixed order: the runner refuses a version the code doesn't know (a downgrade) and a pending stamp older than one already applied (it would run out of order); the Metadata check requires a new stamp later than every migration on `main` and says to restamp otherwise. The schema level the canister reports is the number of migrations applied (106 today, the same value as before).

## Why

On 2026-12-17 eleven ready PRs took about 7 hours to land: each merge sent the others back for another 12-minute run, auto-merge never fired (PR 646 sat green with `main` unchanged for 80 minutes, likely because the full checks come from a dispatched run auto-merge doesn't notice), and parallel migrations needed renumbering plus edits to `MIGRATIONS` and the `.did`. GitHub's merge queue would fix the first two, but it's only offered for organization-owned repos ([GitHub docs](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-a-pull-request-with-a-merge-queue)).

## Rejected alternatives

- Move the repo to a free organization and use GitHub's merge queue: native and batches PRs, but moves the repo and needs app access and the board re-checked. Possible later.
- Mergify: native batching, but an outside app gets write access to `main`.
- Drop "require up to date": faster, but `main` would get trees nobody tested before merging.
- Keep numbered migrations with set-based applying: different databases could apply parallel migrations in different orders.

## Consequences

- To merge, label a ready PR `queue` instead of merging by hand. The train merges one at a time (about one PR per full CI run, ~12 minutes); it doesn't batch.
- A queued PR that fails leaves the queue with a comment; fix it and add `queue` again.
- A migration branch that falls behind a newer stamp on `main` fails Metadata; run `scripts/migration-stamp.sh <file>` after merging `main`. Nothing else to edit.
- Files: `.github/workflows/merge-train.yml`, `scripts/merge-train.sh`, `.github/workflows/ci.yml`, `.github/workflows/metadata.yml`, `.github/workflows/deploy-staging.yml`, `scripts/release-gate.sh`, `canisters/organization/core/build.rs`, `canisters/organization/core/src/migrate.rs`, `scripts/check-pr-metadata.sh`, `scripts/test-check-pr-metadata.sh`, `scripts/migration-stamp.sh`, `CLAUDE.md`, `.github/copilot-instructions.md`, `docs/testing.md`.
