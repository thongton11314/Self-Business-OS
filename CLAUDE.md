# Working rules for Claude sessions

Business OS is the owner's ICP + Rust back-office app. Architecture, security and functionality are approved. Read `README.md` and `docs/hosting-runbook.md` before changing hosting, release or security config.

## Gates you must respect

- **Mockups gate:** no Release 1 feature work starts until issue "[Decision] Approve Release 1 mockups" is closed as approved. Area issues are marked "blocked by" it.
- **Production:** only the owner deploys production (`scripts/deploy-production.sh`). Never run it, never tag a release unless asked.
- **Owner decisions:** anything that changes scope, design, security posture, spending (cycles, paid services) or production goes in an issue labeled `needs-owner` and assigned to `thongton11314`. Don't decide it yourself.

## Filing an issue (every task is an issue first)

Use `gh api repos/thongton11314/Self-Business-OS/issues`. Every issue needs:

| Field | Rule |
|---|---|
| Title | Verb first, plain words: "Add receipt upload to expenses" |
| `type:` label | Exactly one: `feature`, `bug`, `chore`, `docs`, `security`, `spike` |
| `area:` label | At least one: `directory`, `organization`, `files`, `frontend`, `infra`, `i18n` (not needed for `epic` issues). `needs-owner` decision issues skip these field rules. |
| Milestone | The release it ships in: `M1 Mockups approved`, `Release 1`, `Release 2 Payroll`, `Release 3 Vietnamese UI` |
| Parent | Add it as a sub-issue of its product-area epic: Books #8, Expenses #9, Time #10, Documents #11, Payroll #12, Vietnamese UI #13 (`POST .../issues/{epic}/sub_issues` with `sub_issue_id`) |
| Body | Sections: **Goal**, **Acceptance criteria** (checkboxes), **Design reference** (mockup or doc link, or "n/a"), **Out of scope**, **Risk and security impact** |
| Dependencies | If it waits on another issue, add it with `POST .../issues/{n}/dependencies/blocked_by` |

The "Issue triage" check labels incomplete issues `needs-triage` and comments with what's missing. Fix them before starting work.

## Opening a PR

- One issue per PR. Branch from `main`. The PR template's sections are all required.
- First line of the body: `Closes #<issue>` (or `Refs #<issue>` when it doesn't finish the issue).
- Add the same `type:` label as the issue. Area labels are added automatically from changed files.
- Fill **Risk and security impact**: data or permission changes, Candid compatibility, cycles cost; "Low: <why>" if none.
- The `Metadata` check fails without the linked issue, a type label or the risk section.
- Changes under `.github/`, `build/`, `scripts/`, `icp.yaml`, `deny.toml` request the owner's review (CODEOWNERS); wait for it.
- Squash merge only. Claude reviews and merges to `main` once CI and `Metadata` pass; merge deploys to staging.

## Keeping the board current

The project board ([project 15](https://github.com/users/thongton11314/projects/15)) updates itself from GitHub events: new issue or PR → Backlog, PR linked → Review, changes requested → Pushback, merged or closed → Done, reopened → Ready. Your job is to keep the repo data right:

- Blocked by something outside the project: add the `blocked` label and a comment saying what and who.
- Need the owner: open or relabel as `needs-owner`, assign `thongton11314`, and say exactly what to decide.
- Scope changed: update the issue's acceptance criteria before the PR, not after.
- Found extra work: file a new issue with full metadata; don't widen the current PR.
