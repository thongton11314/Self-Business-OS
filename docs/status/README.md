# Done rows waiting to be folded in

Each PR that finishes something adds its row of the Done table in [STATUS.md](../STATUS.md) here, as its own file, instead of appending to the table ([0074](../decisions/0074-faster-ci-and-merges.md), #557). Separate files mean PRs never conflict on the table's last line.

- Name: `YYYY-MM-DD-<issue>-<slug>.md`, for example `2026-12-16-557-faster-ci.md`.
- Content: the row only, in the table's format: `| 2026-12-16 | What was done, in plain words | #557; [notes](design/x.md) |`. Links are relative to `docs/`, as in STATUS.md.
- Read these rows together with STATUS.md: they are part of the project's state.
- `scripts/status-fold.sh` moves every row into the table (by file name, so by date) and deletes the files; run it now and then in any PR. The Security check runs `scripts/status-fold.sh --check`, which fails on a file that isn't a table row.

Other STATUS sections (Phase, In progress, Blocked or open, Next) are still edited in place.
