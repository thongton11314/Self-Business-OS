# Status

Last updated: 2026-12-13. Update this file in the same PR whenever something here changes. Live work is on the [project board](https://github.com/users/thongton11314/projects/15).

## Phase

Foundations are done, staging is live and **the Release 1 mockups are approved** (#7, [0019](decisions/0019-release-1-mockups-approved.md)). Release 1 is planned as an ordered backlog ([release-1-plan.md](release-1-plan.md)) and building has started with the must-fix items: SQLite (#65), the domain core (#66), companies and locations with the central guard (#67, #39), the ledger core (#68) and benchmarks (#38) are done; step 1 of the plan has started with sign-in and the app shell (#69).

## Done

| Date | What | Where |
|---|---|---|
| 2026-12-11 | Architecture, security and functionality approved | [decisions](decisions/README.md) |
| 2026-12-11 | Repo scaffold, CI/CD, reproducible builds, hosting runbook | #1, #2 |
| 2026-12-12 | Staging live on the confidential subnet, auto-deploys from `main` | #3, #4, #5; https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io |
| 2026-12-12 | Project management: board, labels, milestones, issue forms, metadata checks, decision records | #14 |
| 2026-12-12 | Board automation workflow (`Project board`, uses the `GH_PROJECT_KEY` secret) | #20 |
| 2026-12-12 | Owner insights and growth tools designed and added to the mockups (boards 13 to 17) | #23, [0013](decisions/0013-owner-insights-and-growth.md) |
| 2026-12-12 | Customer side redesigned for B2C (Square point of sale, booking, rewards, privacy, cash drawers, cash or split pay); mockup boards 16, 18 to 21 | #25, [0014](decisions/0014-b2c-customers.md) |
| 2026-12-12 | Pre-production review: prioritized must-fix, should-fix and later list (performance, scale, cycles, backups, upgrades, security, observability); fixes filed under epic #31; owner answered the six questions (readable contacts with logged views, files canister per organization, offsite encrypted backups, owner-only drill canister, read-only monitor key; security review quotes later dropped for an automated review by [0018](decisions/0018-automated-security-review.md)) | [review](design/production-readiness-review-2026-12-12.md), #31, #32, [0017](decisions/0017-pre-production-review-answers.md) |
| 2026-12-12 | Release 1 backlog: 9 new epics (#56 to #64) and 42 ready issues (#65 to #106), ordered in [release-1-plan.md](release-1-plan.md) | Project 15 |
| 2026-12-12 | Release 1 mockups approved, with the performance and security plans; feature work unblocked | #7, [0019](decisions/0019-release-1-mockups-approved.md) |
| 2026-12-12 | CI runs canisters in PocketIC: install, upgrade (from the last release once one exists) and Candid backward compatibility | #53, [testing.md](testing.md) |
| 2026-12-12 | Outside services chosen (Resend, SimpleFIN and Plaid, Google map at $0), keys stay in the canister, test-only CI merges allowed | [0020](decisions/0020-integrations-and-test-merges.md), [integrations.md](integrations.md) |
| 2026-12-12 | SQLite in stable memory for the organization canister (WASI build, 64 MiB page cache, survives upgrades) | #65, PR #107 |
| 2026-12-12 | Domain core crate `bos-core`: numbered schema migrations and the append-only audit trail (digests only) | #66 |
| 2026-12-12 | Companies, locations and the central access guard: every method checked against the role matrix (8 roles × every capability × place), denied changes audited, first owner set up by a controller | #67, #39; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | Seeded-data upgrade checks: companies, locations and grants survive an upgrade | #36 |
| 2026-12-12 | Ledger core: US chart of accounts per company, journals with four-eyes approval and limits ($5,000 / $25,000 / owner), verified approval amounts, reversal-only corrections, running balances | #68; [ledger-notes.md](design/ledger-notes.md) |
| 2026-12-12 | Instruction benchmarks on a three-year dataset (10 locations, 100 staff, 300,000 journal lines, 2M audit events) in CI; every screen and write is under a quarter of its budget | #38; [testing.md](testing.md#benchmarks), [baseline](../benchmarks/organization.md) |
| 2026-12-12 | Outcalls and chunked imports spike: outcall module (pricing version 2), sync skeleton, browser CSV batches; measured on staging: replicated ~38M cycles and 3 to 4 s, non-replicated ~9M cycles and 2 s | #41, [outcalls-spike.md](design/outcalls-spike.md) |
| 2026-12-12 | Email and the Integrations page: write-only keys (last 4 shown), Resend sending by timer with retries and idempotency keys, owner alert address, Test connection | #70, PR 114; [integrations.md](integrations.md#connecting-a-service-integrations-page) |
| 2026-12-12 | Invitations by email link or QR code: delegation rule, one-time 7-day codes, optional approval, owner email for Admin invites, join page | #71, PR 115; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | AI assistant designed (ask, open the screen, draft; Claude with personal details removed; everyone in Release 1; outside-assistant connector in Release 2); mockup boards 22 and 23 | #27, [0015](decisions/0015-ai-assistant.md) |
| 2026-12-12 | Sign-in and the app shell: Internet Identity, one-time owner invite, role-shaped menus, scope switcher, dark mode, phone bottom bar, add to home screen; live on staging | #69, PR #111 |
| 2026-12-12 | Grants screen, approval limits per company, 24-hour wait on Admin and Owner grants | #75, PR #112; owner email for the wait in #118; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | GitHub button that creates the staging owner invite (no laptop needed); link delivered as a 1-day private artifact | #120, PR 121; [hosting-runbook.md](hosting-runbook.md#first-owner-sign-in) |
| 2026-12-12 | Staging topped up by the owner (1.1T cycles) and redeployed; owner's NNS principal added as a staging controller by the new GitHub button | #124, PR 125; [0021](decisions/0021-owner-nns-principal-controls-staging.md) |
| 2026-12-12 | Team directory and job records: HR adds people and jobs per company, managers see their location, staff see themselves; "Me" profile with language, theme and time zone | #76, PR 135; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | Clock in and out: one tap per job, client or project tags (required by place or title), cash tips at clock-out, offline entries flagged, managers see who is in and fix forgotten clock-outs | #81, PR 138; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Weekly timesheets: staff submit their week per place, managers approve or send back with a note, more than 10 hours of overtime goes to the owner, nobody approves their own; approved time is locked, reopened with an audited reason, and offered to invoices as approved, unbilled time | #82; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Files: receipts and documents go to the organization's files canister in 1 MiB chunks with five-minute, single-use tickets; photos shrunk in the browser to about 200 KB; SHA-256 checked; resumable; only the uploader and book readers download | #79, PR 142; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Expense claims: staff snap a receipt and claim with amount, date, vendor, category, client and location; drafts, submit, receipt required over $75, duplicate receipts flagged; managers, accountants and the owner see and send back claims at their places | #83, this PR; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Vendor bills: vendors with payment terms; bills and credit notes with lines by expense account and location and an attached bill; someone else approves within their expense limit and the bill posts to accounts payable; full or partial payments; a repeated vendor invoice number warns; aging by vendor. Petty cash is a follow-up | #84, this PR; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Claim approval: reviewers approve from the queue with the receipt on the card; within their expense limit it's final, above it it moves to someone with a higher limit; the final approval posts a reimbursement bill to the claimant at the location (employee reimbursements payable), and paying it marks the claim reimbursed | #85, this PR; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | Guided setup and business setup: Home checklist (8 steps, skippable), companies and locations with addresses, job titles, business lines and programs, owner-only loans and past years (charts only, never the books) | #74, PRs 117, 122 and 123; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-12 | Full design review: mockups, design doc and decisions checked against each other and made consistent; owner answered the six open questions (role menus, win-back offers and shifts in Release 2, sales tax report in Release 1, no auto-approval) | #29, [0016](decisions/0016-design-review-answers.md) |
| 2026-12-12 | Metadata check: rules moved to `scripts/check-pr-metadata.sh` (run locally before pushing), waits 60 s for the type label so PRs stop failing on open, prints the fix for each miss | #130 |
| 2026-12-12 | Direction: one business per install so Business OS can later be sold to many businesses or outright; new-customer provisioning after Release 1 | [0022](decisions/0022-one-business-per-install.md), #126 |
| 2026-12-12 | Bank accounts and the bank inbox: accounts per company with a dated location, CSV, OFX and Excel import with a saved column mapping, batches that resume, duplicates removed | #87; [money-in-notes.md](design/money-in-notes.md) |
| 2026-12-12 | Square sales: the owner pastes a Square token, admins pick each location's Square location, sales are read every 15 minutes and each closed day posts once per location (sales by business line, tax, tips, card, cash, fees, refunds) with the card deposit to expect; Sales screen | #90; [money-in-notes.md](design/money-in-notes.md#square-sales-and-daily-posting-90) |
| 2026-12-12 | Customer records: matched from Square by id, email or phone (blind index), staff see first name, last initial and visits, managers and the owner open contact details with every view logged, export and delete on request; Customers tab on the Sales screen | #93; [money-in-notes.md](design/money-in-notes.md#customer-records-93) |
| 2026-12-12 | Periods: soft and hard close, close checklist per location, owner-only reopen with a 24-hour wait, opening balances; posts into a closed month are denied | #95; [ledger-notes.md](design/ledger-notes.md#periods-and-close-95) |
| 2026-12-12 | Books screens: chart of accounts (add, rename, archive), journal entry with keyboard shortcuts and a live balance check, journals with approve, send back and reverse, trial balance, general ledger with keyset paging, Periods with the close checklist and reopen, opening balances from a trial balance file | #96 |
| 2026-12-12 | Statements: P&L (accrual or cash basis), balance sheet and cash flow by location, company or the whole organization, from running balances, with drill-down to ledger lines; location managers see only their location; Reports screen | #97; [reports-notes.md](design/reports-notes.md) |
| 2026-12-12 | Business-client invoices: clients with billing method, terms and delivery; drafts, send with the next number and a books entry; private link the client opens without an account (only its hash kept); partial payments; credits over $500 go to the owner; aging and overdue reminders; print or save as PDF. Hourly invoices from approved, unbilled time, marked billed so it can't be invoiced twice | #86; [invoices-notes.md](design/invoices-notes.md) |
| 2026-12-13 | Attachments on journals and invoices; share links for a company's files (1 to 7 days, revocable, only the code's hash kept, every download attempt logged, visitor signs in without an account) | #80; [shares-notes.md](design/shares-notes.md) |
| 2026-12-13 | Month-end versions frozen at each sign-off (never change; reopened months get a new version), the CPA package as PDF and Excel from a version (downloaded in checked parts, audited, or shared by a 7-day link), and sales tax collected by state and location from point-of-sale data | #98; [report-versions-notes.md](design/report-versions-notes.md) |
| 2026-12-13 | CI minutes cut without weakening checks: build image cached, docs-only changes skip Rust, Benchmarks and Reproducible build, board and triage bots skip no-op events; usage measured. Owner removed automatic Copilot review and the Codespaces prebuild | #139, [0023](decisions/0023-no-automatic-copilot-review.md); [testing.md](testing.md#ci-minutes) |
| 2026-12-13 | CI runs the full required checks once per PR, when it is labeled `ready`; each push before that gets one quick job; Benchmarks and Reproducible build run only on `main`, which no longer repeats the rest after merge. Roughly halves Actions minutes | #164, [0025](decisions/0025-full-ci-once-per-pr.md); [testing.md](testing.md#ci-minutes) |
| 2026-12-13 | Repo made public by the owner (free Actions minutes). History scanned clean; fork PRs can't reach secrets (board and full-CI dispatch skip them); owner settings listed in the runbook | [0026](decisions/0026-public-repo.md); [hosting-runbook.md](hosting-runbook.md#the-repo-is-public-0026) |
| 2026-12-13 | Design doc states the performance rules (verified amounts by update call, balance and rollup keys, daily metrics, keyset paging, replies under 2 MiB, bounded page cache) and that session length is enforced in the browser; snapshot refreshed to revision 136 | #45, #150 |
| 2026-12-13 | Role-shaped Home: one update call returns what the caller's grants reach (cash with the week's change and a 4-week projection against the floor, this month against last, what waits for their approval, alerts for low cash, overdue clients, unusual spend, approvals waiting over 2 business days and security changes, location health dots with the reason, what's coming up, people clocked in, the bank inbox). Owner sets margin targets and cash floors; an hourly timer fills the daily metrics table | #100, #157; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Email timer no longer spins when email isn't connected: it re-ran every round for a queued email on staging and burned about 1.2T cycles overnight | #151 |
| 2026-12-13 | ICP hosting tracked, tested and watched: incident log with measured costs, CI cycle-cost tests (idle burn, upgrade budget), Cycles monitor every 6 hours with a needs-owner alert issue, budget guard counts top-ups; staging deploys at most hourly (cap 3T, set by the owner) | #155, #156, [0024](decisions/0024-staging-deploys-at-most-hourly.md); [hosting-incidents.md](hosting-incidents.md) |
| 2026-12-13 | Metadata check catches clashing or skipped organization migration numbers against the base branch and names the next free one; tested in CI | #161 |
| 2026-12-13 | Tasks inbox: approvals waiting for each person (claims, timesheets, bills, invoice credits) worked out live from their current grants, so one decided by another approver or moved with a grant leaves the inbox; reminders people set for themselves; mentions (ready for comments); approvals due 2 business days after they arrive, then late, and an hourly email tells each approver once per late item | #104, this PR; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Dashboards: the 14 Release 1 widgets, Owner, Location manager, Accountant and HR templates, an admin builder (order, size, period lock, roles, up to 24 widgets), personal views, a filter bar (period, company, location, client), click a bar or tile to narrow to that place or client, a table view and PNG and CSV export on every widget. Each widget reads only what the viewer's grants reach | #101, this PR; [access-model-notes.md](design/access-model-notes.md) |
| 2026-12-13 | Weekly digest email: Monday 7 AM in each recipient's local time (an admin can change the day and hour or turn it off), once per person per day, through daylight saving. The owner and each location manager with a work email get their own Home in one email: cash and the week's change, revenue and expenses by location, top 3 alerts, approvals waiting, what's due this week, with links into the app | #103, this PR; [access-model-notes.md](design/access-model-notes.md) |

## In progress

| What | Issue | Notes |
|---|---|---|
| Sign-in and the app shell: Internet Identity, one-time owner invite, role-shaped menus, scope switcher, dark mode, phone bottom bar, add to home screen | #69 | Pages behind the menus are placeholders until their features ship |
| Step 2, daily work: directory (#76), then clock in (#81), timesheets (#82), files (#79), expense claims (#83), bills (#84), claim approval (#85) | #76, #79, #81 to #85 | Built in the main thread, one PR per issue |
| Step 3 of the plan, money in: cash drawers (#92), point-of-sale file import (#91), feeds (#88), matching (#89) | #87 to #93 | Bank inbox (#87), Square (#90) and customers (#93) done; the rest in plan order. Staging check of Square waits for the owner's sandbox token |

## Blocked or open

| What | Waiting on | Notes |
|---|---|---|
| Offline backup key as a staging controller | Owner (#33) | Runbook step 2; staging has only the owner identity and the CI key. Must be done before production is created |
| Production canisters | Owner, after Release 1 is ready | Runbook step 5; owner-only spend. Creating them comes first (the sign-in origin, backups and monitoring in #31 need them); real data and staff wait until the must-fix items in #31 are done, including the automated security review (#48, [0018](decisions/0018-automated-security-review.md)) |
| Bank choice for feeds | Owner | Open question in the design doc: which US banks |
| Payroll route for Release 2 | Owner, before Release 2 | Gusto's API is partner-only and does not support a company connecting its own account (0020) |
| Google Maps key | Locations map feature | Owner created the key (2026-12-12, staging address only); paste it into the staging Integrations page when the map ships ([integrations.md](integrations.md)) |
| Email sending domain | Owner, before invitations ship | Resend needs a domain the owner controls |

## Next

1. Owner creates the offline backup key (#33).
2. Step 1 of the plan: guided setup (#74), grants and limits (#75). Owner: verify a sending domain in Resend and paste the key on the staging Integrations page, so invitation and alert emails go out.
3. Build the rest of Release 1 in the order of [release-1-plan.md](release-1-plan.md); each merge lands on staging.
