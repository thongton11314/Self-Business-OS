# 0011. Board moves run in Actions with an owner-made project token

- Status: Accepted (adds to 0008)
- Approved: 2026-12-12 by the owner, who created the token for this purpose and asked for it to be set up in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdVy3RY3z4qA7vXu3UmVGUmw), for issue #20
- Amended: 2026-12-12 by the owner, who chose "Classic token, project scope only" over a classic token with `repo` scope or no token, in the same thread

## Decision

- The `Project board` workflow (`.github/workflows/project-board.yml`) adds every issue and PR to [project 15](https://github.com/users/thongton11314/projects/15) and sets Status: new issue to Backlog, `needs-owner` to Needs owner, `blocked` to Blocked, draft PR to In Progress, PR ready (and the issues it closes) to Review, changes requested to Pushback, closed or merged to Done, issue reopened to Ready.
- It authenticates with the `GH_PROJECT_KEY` repo secret: a classic token the owner creates and stores themselves, with only the `project` scope (no `repo`). Fine-grained tokens only get a Projects permission for organization boards, so GitHub refused one for this user-owned board on the first run. It never appears in chat, code or logs.
- Built-in project workflows may stay on; the Actions workflow sets the same statuses, so they agree.

## Why

`GITHUB_TOKEN` cannot write to a user-owned project, and built-in project workflows can't react to labels or to a PR linking an issue. CLAUDE.md promises those moves.

## Rejected alternatives

- Built-in workflows only: no Needs owner, Blocked or linked-issue moves.
- A GitHub App: more setup for a one-person board.
- A fine-grained token: tried first; GitHub refuses it for user-owned projects.
- A classic token with `repo` scope: full access to every private repo, more than the board needs.

## Consequences

- When the token expires, the job fails until the owner saves a new one (runbook "Secrets and keys").
- Renaming a Status column needs the workflow updated; options are matched by name.
- Without the secret the job skips with a notice rather than failing.
