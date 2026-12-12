# Release 1 plan

The ordered backlog for Release 1, made on 2026-12-12 after the mockups were approved ([0019](decisions/0019-release-1-mockups-approved.md)). Every item is an issue on the [project board](https://github.com/users/thongton11314/projects/15) under the Release 1 milestone, with its dependencies set as "blocked by". Build top to bottom; items in the same step can run in parallel threads once their dependencies are merged. Update this file when the order or the epics change.

## Epics

| Epic | Covers |
|---|---|
| #31 Production readiness | Pre-production review fixes |
| #56 Platform, sign-in and admin portal | Sign-in, invitations, audit, email, Integrations page, admin operations |
| #57 Organization and access | Companies, locations, grants, limits, guided setup, catalogs |
| #58 People and HR | Directory, hiring, offboarding, vetKeys fields |
| #8 Books | Accounts, journals, balances, periods, books screens |
| #9 Expenses / #10 Time / #11 Documents | Claims and approvals / clock and timesheets / files and share links |
| #59 Bills and invoices | Vendors, bills, invoices |
| #60 Bank | Accounts, file import, feeds, matching, reconciliation |
| #61 Sales and customers | Square, file import, cash drawers, customers, loyalty |
| #62 Reports and insights | Statements, CPA package, sales tax, Insights |
| #63 Home, dashboards and tasks | Role homes, alerts, builder, map, digest, Tasks |
| #64 AI assistant | Ask, Open this, drafts |

## Order

| Step | Issues | Why here |
|---|---|---|
| 0. Must fix before books code | #65 SQLite build, #66 domain core and audit, #67 companies and locations, #39 central guard and role matrix, #68 ledger with #38 benchmarks, #45 design rules | Storage, authorization and speed limits are expensive to change once data exists |
| 0b. In parallel (owner review) | #35 deploy and rollback scripts, #43 release gates, #37 sign-in origin, #42 metrics, #52 frontend lint | Hosting and release safety; #37 before the first real sign-in |
| 1. Sign-in and setup | #69 sign-in and app shell, #41 outcalls spike, #70 email and Integrations page, #71 invitations, #74 guided setup, #75 grants and limits | Nobody can use anything before this |
| 2. Daily work | #79 files, #76 directory, #81 clock in, #82 timesheets, #83 expense claims, #84 bills, #85 claim approval | Staff and managers' daily loop (boards 2 and 5) |
| 3. Money in | #87 bank file import, #90 Square, #91 POS file import, #92 cash drawers, #93 customers, #88 feeds, #89 matching | Real transactions reach the books |
| 4. Month-end | #95 periods, #96 books screens, #97 statements, #98 CPA package and sales tax, #80 share links, #86 invoices | Accountant and CPA |
| 5. Owner views | #100 role homes and alerts, #104 tasks, #101 dashboards, #102 map, #103 digest, #99 insights, #94 loyalty | Built on the data above |
| 6. Assistant and admin | #105 ask, #106 drafts, #72 audit search and comments, #73 admin operations, #77 hiring, #78 vetKeys | Uses every guarded method |
| 7. Go-live gates | #46 privacy basics, #48 automated security review, #34 offsite backups and drills, #40 monitoring, #33 backup key (owner) | Before real data ([0018](decisions/0018-automated-security-review.md)) |

## Parallel work

Steps 2 to 6 split into independent modules once step 1 is merged: daily work, money in, and month-end can each run in their own thread. Each thread follows CLAUDE.md and touches only its module's tables (design doc "Modules").

## Copilot

Small, ready, judgment-free items get the `copilot` label: #91 point-of-sale file import (after #90 defines the import format). CI and workflow changes such as #52 stay with Claude (CLAUDE.md, Copilot section).
