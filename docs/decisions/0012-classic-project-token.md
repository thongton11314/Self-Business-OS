# 0012. Board token is a classic token with only the project scope

- Status: Accepted (supersedes the token type in 0011; its workflow rules stand)
- Approved: 2026-12-12 by the owner, who chose "Classic token, project scope only" on a decision card in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdVy3RY3z4qA7vXu3UmVGUmw), for issue #20

## Decision

`GH_PROJECT_KEY` holds a classic personal access token owned by the owner with only the `project` scope. No `repo` or other scopes.

## Why

0011 planned a fine-grained token. On its first run GitHub answered "Resource not accessible by personal access token": fine-grained tokens only get a Projects permission for organization boards, and project 15 is user-owned. A project-only classic token works, including for this private repo's issues and PRs (checked after #21 merged: PR #21 and issue #20 moved to Done, issue #7 to Needs owner).

## Rejected alternatives

- Fine-grained token: refused for user-owned projects.
- Classic token with `repo` scope: full access to every private repo, more than the board needs.
- No token, built-in board workflows only: no Needs owner, Blocked or linked-issue moves.

## Consequences

- Rotation: before it expires, make a new classic token with only `project` ticked, save it over the secret, delete the old one (runbook "Secrets and keys").
- If the board ever moves to an organization, switch to a fine-grained token with Organization → Projects.
