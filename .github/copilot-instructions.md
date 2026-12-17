# Instructions for GitHub Copilot

Business OS is an ICP + Rust back-office app (Rust canisters under `canisters/`, frontend under `frontend/`). Claude is the primary developer here; you help with small tasks it hands you, and with code review when someone requests one on a PR (automatic review is off, decision 0023). Read `CLAUDE.md` for the full rules. The essentials:

## When reviewing a PR

- Focus on correctness, security (access control, input validation, secrets, personal data in logs), Candid backward compatibility, and missing tests.
- Skip style nits that `cargo fmt`, `clippy` or the frontend linter already enforce.
- Don't repeat a comment that was already answered.

## When working on an issue assigned to you

- Do only what the issue's scope and acceptance criteria say. If something is unclear or needs a decision, stop and say so in the PR instead of guessing.
- PR title: conventional commit, `type(scope): summary` (types: feat, fix, chore, docs, refactor, test, ci, build, perf, security).
- PR body: fill every section of `.github/pull_request_template.md`. First line `Closes #<issue>`. Fill "Risk and security impact" ("Low: <why>" if none).
- Add the same `type:` label as the issue, right after the PR is created.
- Push in few, larger steps; each push runs only a quick check. When the PR is complete, add the `ready` label to start the full required CI (decision 0025); it can't merge without it.
- Before pushing, run `scripts/check-pr-metadata.sh --title "..." --body-file <body> --labels "type: ..."`; it runs the same rules as the required Metadata check, including that a new migration takes the next free number on `main` and that the added lines have no merge-conflict markers.
- A new organization migration is `YYYYMMDDHHMM_slug.sql` (UTC), made with `scripts/migration-stamp.sh <slug>`; don't edit `migrate.rs` (decision 0085).
- Record finished work as one new file `docs/status/YYYY-MM-DD-<issue>-<slug>.md` holding its Done row (`| date | what | where |`); don't append to the table in `docs/STATUS.md` (decision 0076).
- Add tests for new behavior. Run `cargo test --workspace` and, in `frontend/`, `npm run typecheck` and `npm test` before finishing.
- Never touch `scripts/deploy-production.sh`, release tags, `icp.yaml`, `deny.toml`, `.github/workflows/`, or anything holding keys. Never add secrets, PEM files or seed phrases.
- Don't merge. Claude reviews and merges.
