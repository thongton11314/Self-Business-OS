# 0038. Release 2 access and sharing mockups and ownership handover rules

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project chat ("Approve you recommendation", answering the recommendations from #328); recorded in #328

## Decision

Mockup boards 37 to 39 on the [Release 2 canvas](https://claude.ai/artifact/UtphNKaom8RnszqVEYA7sG) are the design for this work:

| Board | Screen | Issue |
|---|---|---|
| 37 | Invite people from a CSV or Excel file: up to 200 rows, every row checked before anything is sent, each row an ordinary invite with the usual rules and optional approval; Admin and Owner can't be bulk invited | #325 |
| 38 | Hand over ownership: the owner starts, the new owner accepts, a 72-hour wait in which either can cancel, emails at every step | #326 |
| 39 | Saved views and shared links on dashboards: a view keeps filters, never numbers; whoever opens a link sees only what their own access allows | #327 |

Ownership handover rules (security posture, decided by the owner):

- The old owner chooses when starting: stay on as Admin, or leave the organization.
- Both people confirm with an authenticator code: the owner to start, the new owner to accept.
- The handover moves the Owner role inside the app only. The canisters' hosting controllers and the offline backup identity stay with the owner and move only by the hosting runbook. No tokens or cycles move.

## Why

They follow the design doc's Release 2 rows (bulk invitations, ownership transfer with the 72-hour wait, saved views and shareable links that respect access) in the look of the approved boards.

## Rejected alternatives

- Old owner always stays as Admin, or always loses access: less control for the person handing over.
- Authenticator code only from the new owner: a stolen session of the current owner could start a handover.

## Consequences

Feature work on #325 to #327 may start (milestone "Release 2"). Each follows decision 0037: one guarded core function behind the screen, the endpoint and any Ask tool, and a real route.
