# Working rules for Claude sessions

Business OS is the owner's ICP + Rust back-office app. Chat history and Claude memory are not kept between sessions, so **this repo is the only memory**. Anything decided or learned that a later session needs goes into the repo, in the same PR.

## Read first, every session

1. `docs/STATUS.md` and the row files in `docs/status/`: where the project is, what's blocked, what's next.
2. `docs/decisions/README.md` and the records it lists: what the owner approved. Don't contradict them; propose a new record instead.
3. `docs/design/business-os-design.md`: full design detail (snapshot of the live design doc).
4. `docs/hosting-runbook.md` before touching hosting, release or security config.
5. `docs/testing.md` before adding tests or changing CI: the test layers and the rules for feature PRs.
6. `docs/icp-playbook.md` before work that changes cycle cost (calls, timers, deploys, subnets): what costs cycles here and how to measure it.

## Keep the memory current

- A decision changed or was made: add a record in `docs/decisions/` (copy `template.md`; supersede, don't rewrite). Only the owner approves decisions; link where they did.
- Project state changed (something done, started, blocked or unblocked): update `docs/STATUS.md`. Something done: don't append to the Done table; add one file `docs/status/YYYY-MM-DD-<issue>-<slug>.md` holding its row (`| date | what | where |`), so PRs don't collide on the table's last line ([0076](docs/decisions/0076-faster-ci-and-merges.md)). `scripts/status-fold.sh` folds those files into the table now and then.
- The live design doc changed: refresh the snapshot in `docs/design/` in the same PR.
- The `Metadata` check fails a PR that touches `icp.yaml`, `deny.toml`, `build/`, `scripts/`, `.github/workflows/`, or a `.did` file without also changing `docs/`. Only add the `no-docs-needed` label when nothing in the docs is affected, and say why in the PR.

## Gates you must respect

- **Mockups gate:** no Release 1 feature work starts until issue "[Decision] Approve Release 1 mockups" is closed as approved. Area issues are marked "blocked by" it.
- **Production:** only the owner deploys production (`scripts/deploy-production.sh`). Never run it, never tag a release unless asked.
- **Owner decisions:** anything that changes scope, design, security posture, spending (cycles, paid services) or production goes in an issue labeled `needs-owner` and assigned to `thongton11314`. Don't decide it yourself.

## Naming

| Thing | Convention | Example |
|---|---|---|
| Issue | `[Area] Verb object`; Area is the product module (Books, Expenses, Time, Documents, Payroll, Platform...) | `[Expenses] Add receipt photo upload` |
| Owner decision issue | `[Decision] Topic` | `[Decision] Expense approval limits` |
| PR title (becomes the squash commit) | Conventional commit: `type(scope): summary`, types `feat`, `fix`, `chore`, `docs`, `refactor`, `test`, `ci`, `build`, `perf`, `security` | `feat(expenses): add receipt photo upload` |
| Branch | `type/<issue>-<slug>`, unless the session's environment assigns a branch name | `feat/23-receipt-upload` |

The `Metadata` check enforces the PR title format.

## Working autonomously

Goal: take a task from Ready to merged without stopping to ask.

1. **Check the definition of ready** before writing code. A task is ready when its issue has: goal and user story, scope in and out, Given/When/Then acceptance criteria, design reference, data and permissions (roles, limits, audit), edge cases, security and privacy notes, dependencies, a test plan, and no unanswered open questions. The Task issue form has these fields.
2. **Answer gaps from the repo first:** decision records, the design doc snapshot, STATUS, existing code and tests. Most "questions" are already answered there.
3. **Decide reversible, low-risk details yourself** (naming, layout within the approved mockup, internal structure, test approach, defaults that are easy to change later). List each choice under "Choices I made" in the PR description so the owner can overturn it.
4. **Batch what's left into one Owner decision issue** (`[Decision] ...`, assigned to the owner, `needs-owner`): every question with options, a recommendation, and a default. Link it from the task and keep working on the parts it doesn't block.
5. **Stop and wait only for:** anything irreversible, anything that spends money, security posture, scope changes, or production. These never take a default; they wait for the owner's explicit answer.
6. **Record answers:** when the owner answers, add or update a decision record in `docs/decisions/`, update the task's acceptance criteria, close the decision issue.

## Definition of done

- Every acceptance criterion met and ticked in the PR.
- Tests added for new behavior; CI (Rust, Frontend, Security, Metadata) green.
- Candid changes backward compatible, or the break is explained and approved.
- Security notes from the issue addressed; no secrets or personal data in code, logs or fixtures.
- `docs/STATUS.md` (or a `docs/status/` row file) and decision records updated if anything changed; choices made are listed in the PR.
- Merged to `main` and the post-merge CI on `main` green (integration and browser tests on a local replica, with screenshots); on staging with the next deploy (owner's request or every 20 merges) ([0052](docs/decisions/0052-staging-deploys-for-big-updates.md)), and checked there if user-facing.
- AI-ready and easy to reach ([0037](docs/decisions/0037-ai-ready-and-easy-navigation.md)): logic sits in one guarded core function used by the screen, the endpoint and any Ask tool; the screen has a menu place or link and a real route, and tasks link to where they are acted on.

## Filing an issue (every task is an issue first)

Use `gh api repos/thongton11314/Self-Business-OS/issues`. Every issue needs:

| Field | Rule |
|---|---|
| Title | `[Area] Verb object` (see Naming) |
| `type:` label | Exactly one: `feature`, `bug`, `chore`, `docs`, `security`, `spike` |
| `area:` label | At least one: `directory`, `organization`, `files`, `frontend`, `infra`, `i18n` (not needed for `epic` issues). `needs-owner` decision issues skip these field rules. |
| Milestone | The release it ships in: `M1 Mockups approved`, `Release 1`, `Release 2 Payroll`, `Release 3 Vietnamese UI` |
| Parent | Add it as a sub-issue of its product-area epic: Books #8, Expenses #9, Time #10, Documents #11, Payroll #12, Vietnamese UI #13, Production readiness #31, Platform #56, Organization and access #57, People #58, Bills and invoices #59, Bank #60, Sales and customers #61, Reports and insights #62, Home and tasks #63, AI assistant #64 (order: `docs/release-1-plan.md`) (`POST .../issues/{epic}/sub_issues` with `sub_issue_id`) |
| Body | The Task form's sections (definition of ready above): goal, scope, Given/When/Then criteria, design reference, data and permissions, edge cases, security, dependencies, test plan, open questions |
| Dependencies | If it waits on another issue, add it with `POST .../issues/{n}/dependencies/blocked_by` |

The "Issue triage" check labels incomplete issues `needs-triage` and comments with what's missing. Fix them before starting work.

## Opening a PR

- One issue per PR. Branch from `main`. The PR template's sections are all required.
- **Migration names** ([0086](docs/decisions/0086-merge-train.md)): a new file in `canisters/organization/core/src/migrations/` is `YYYYMMDDHHMM_slug.sql` in UTC; make it with `scripts/migration-stamp.sh <slug>`. The build picks it up; don't edit `migrate.rs`. 0001 to 0113 never change. If `main` gets a newer stamp first, the Metadata check fails: merge `main` and run `scripts/migration-stamp.sh <file>`.
- **Before pushing, run the Metadata check yourself** with the title, body and labels you will use: `scripts/check-pr-metadata.sh --title "feat(books): ..." --body-file /tmp/pr.md --labels "type: feature"`. It runs the same rules as CI against `git diff origin/main...HEAD` (including no merge-conflict markers in added lines) and prints the fix for each miss. After opening, `scripts/check-pr-metadata.sh --pr <n>` gives CI's answer for the live PR.
- **Push less, label `ready` when done** ([0025](docs/decisions/0025-full-ci-once-per-pr.md)). Each push runs a quick check only; commit locally and push when a piece works. When the PR is complete, add the `ready` label: that starts the full required CI (Rust, Frontend, Security), and the PR can't merge without it. Run `cargo test -p integration-tests --locked` locally first when canisters changed.
- **Add the `type:` label in the very next call after creating the PR.** The create-PR API can't set labels; the check waits up to 60 s for it, then fails. (Until #130, 16 of 19 Metadata failures were this race.)
- First line of the body: `Closes #<issue>` (or `Refs #<issue>` when it doesn't finish the issue).
- Add the same `type:` label as the issue. Area labels are added automatically from changed files.
- Fill **Risk and security impact**: data or permission changes, Candid compatibility, cycles cost; "Low: <why>" if none.
- The `Metadata` check fails without the linked issue, a type label or the risk section. Its rules live in `scripts/check-pr-metadata.sh`; CI runs the base branch's copy, so a PR that changes the rules is checked by the old ones.
- Changes under `.github/`, `build/`, `scripts/`, `icp.yaml`, `deny.toml` request the owner's review (CODEOWNERS); wait for it. Exception ([0020](docs/decisions/0020-integrations-and-test-merges.md)): a PR that changes CI only to add tests or checks may merge once checks pass, unless it adds secret access, a deployment environment or broader token permissions. Deploy, release, hosting and security config always wait.
- Outside-service keys the app uses (Square, banks, email, Claude, maps) never go in chat, issues or GitHub secrets; the owner pastes them into the app ([docs/integrations.md](docs/integrations.md)).
- **Merge with the train** ([0086](docs/decisions/0086-merge-train.md)): once a PR is reviewed and `ready`, add the `queue` label. The merge train brings it up to date, waits for the required checks on that head and squash-merges it, one PR at a time, then runs CI on `main`. If it drops the PR it comments why; fix it and add `queue` again. Don't merge by hand while PRs are queued.
- Squash merge only. Claude reviews and queues PRs for `main` once CI and `Metadata` pass; CI on `main` then validates the merge on a local replica. Staging deploys when the owner asks, or by itself every 20 merges ([0052](docs/decisions/0052-staging-deploys-for-big-updates.md)); when a big update is ready, tell the owner and wait. Then dispatch **Deploy staging** with a reason naming their request (`gh api -X POST repos/thongton11314/Self-Business-OS/actions/workflows/deploy-staging.yml/dispatches -f ref=main -f 'inputs[reason]=...'`); it skips within 24 hours of the last deploy unless `inputs[urgent]=true`, which is only for an urgent fix or release the owner asked for. Never deploy on your own or per PR.

## Working with GitHub Copilot

Copilot is a helper; you are primary ([decision 0010](docs/decisions/0010-copilot-as-helper.md)).

- **Copilot code review** no longer runs automatically ([0023](docs/decisions/0023-no-automatic-copilot-review.md), to save Actions minutes). If someone requests one on a PR, read its comments, fix what is right, and reply in one line on what you reject. It is never a required check.
- **Handing a task to Copilot:** only small issues that meet the definition of ready and need no judgment calls (clear bug fix, tests, docs, small refactor). Add the `copilot` label and assign Copilot to the issue (the owner can also assign it from the issue page). Never hand it anything gated, security-related, touching hosting/release config, or needing an owner decision.
- **Copilot's PRs** are reviewed and merged by you under the same rules: checks green, template filled, criteria met. Copilot never merges or deploys.
- Copilot reads `.github/copilot-instructions.md`; keep it in step with this file.

## Keeping the board current

The project board ([project 15](https://github.com/users/thongton11314/projects/15)) updates itself from GitHub events: new issue or PR → Backlog, PR linked → Review, changes requested → Pushback, merged or closed → Done, reopened → Ready. Your job is to keep the repo data right:

- Blocked by something outside the project: add the `blocked` label and a comment saying what and who.
- Need the owner: open or relabel as `needs-owner`, assign `thongton11314`, and say exactly what to decide.
- Scope changed: update the issue's acceptance criteria before the PR, not after.
- Found extra work: file a new issue with full metadata; don't widen the current PR.
