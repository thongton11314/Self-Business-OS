# Decision records

Each file records one approved decision: what was decided, why, and what it rules out. They are the project's memory. Claude sessions read them before starting work, because chat history is not kept between sessions.

| # | Decision | Approved | Status |
|---|---|---|---|
| [0001](0001-platform-icp-rust.md) | Build on the ICP confidential subnet in Rust | 2026-12-11 | Accepted (files canister per organization by 0017) |
| [0002](0002-architecture.md) | Architecture: the 16 decisions and the admin portal | 2026-12-11 | Accepted (data model amended by 0013; backups #6 and scale #8 amended by 0017) |
| [0003](0003-security-by-design.md) | Security by design: the 24 controls | 2026-12-11 | Accepted (#19 amended by 0009; AI assistant controls added by 0015; #21 and #23 drills amended by 0017; #24 superseded by 0018) |
| [0004](0004-functionality-and-releases.md) | Functionality and release scope | 2026-12-11 | Accepted (amended by 0013, 0015 and 0016; module 7 B2B customer scope superseded by 0014) |
| [0005](0005-brand-and-mockups-gate.md) | Brand, and no feature work before mockups are approved | 2026-12-11 | Accepted (gate opened by 0019) |
| [0006](0006-ci-cd-and-releases.md) | CI/CD and release pipeline | 2026-12-11 | Accepted (staging cadence amended by 0024; CI cadence by 0025) |
| [0007](0007-hosting-setup.md) | Hosting setup: confidential subnet, controllers, keys | 2026-12-11 | Accepted |
| [0008](0008-project-management-and-repo-memory.md) | Project management, and the repo as the source of truth | 2026-12-12 | Accepted |
| [0009](0009-claude-merges-to-main.md) | Claude merges to main; the owner approves production | 2026-12-12 | Accepted (test-only CI merges by 0020) |
| [0010](0010-copilot-as-helper.md) | GitHub Copilot helps; Claude stays primary | 2026-12-12 | Accepted (automatic review removed by 0023) |
| [0011](0011-board-automation-token.md) | Board moves run in Actions with an owner-made project token | 2026-12-12 | Superseded by 0012 (token type) |
| [0012](0012-classic-project-token.md) | Board token is a classic token with only the project scope | 2026-12-12 | Accepted |
| [0013](0013-owner-insights-and-growth.md) | Owner insights and growth tools: trends, run rate, ROI, loyalty, loans | 2026-12-12 | Accepted (loyalty row and customer parts of the release split superseded by 0014) |
| [0014](0014-b2c-customers.md) | Customers are mostly people: Square point of sale, booking, rewards, privacy | 2026-12-12 | Accepted (contact protection amended by 0017) |
| [0015](0015-ai-assistant.md) | AI assistant: ask, open the screen, draft; manual stays complete | 2026-12-12 | Accepted (schedule-change drafts moved to Release 2 by 0016) |
| [0016](0016-design-review-answers.md) | Design review answers: role menus, win-back offers in R2, shifts in R2, sales tax report in R1, no auto-approval | 2026-12-12 | Accepted |
| [0017](0017-pre-production-review-answers.md) | Pre-production review answers: readable contacts with logged views, files canister per organization, offsite encrypted backups, owner-only drill canister, read-only monitor key, security review quotes now | 2026-12-12 | Accepted (#6 superseded by 0018) |
| [0018](0018-automated-security-review.md) | Security review before go-live is automated and in depth, not an outside reviewer | 2026-12-12 | Accepted |
| [0019](0019-release-1-mockups-approved.md) | Release 1 mockups approved; feature development starts | 2026-12-12 | Accepted |
| [0020](0020-integrations-and-test-merges.md) | Outside services for Release 1 (Resend, SimpleFIN and Plaid, Google map), keys in the canister, test-only CI merges | 2026-12-12 | Accepted |
| [0021](0021-owner-nns-principal-controls-staging.md) | The owner's NNS app principal also controls staging (added by a GitHub button) | 2026-12-12 | Accepted |
| [0022](0022-one-business-per-install.md) | One business per install, with a path to new customer installs (#126) | 2026-12-12 | Accepted |
| [0023](0023-no-automatic-copilot-review.md) | No automatic Copilot code review and no Codespaces prebuild, to save Actions minutes (#139) | 2026-12-13 | Accepted |
| [0024](0024-staging-deploys-at-most-hourly.md) | Staging deploys at most once an hour, to cut upgrade cycles (#156) | 2026-12-13 | Superseded by 0041 |
| [0025](0025-full-ci-once-per-pr.md) | Full CI runs once per PR, when labeled `ready`; quick job on each push (#164) | 2026-12-13 | Accepted |
| [0026](0026-public-repo.md) | The repo is public (free Actions minutes); fork PRs never reach secrets | 2026-12-13 | Accepted |
| [0027](0027-open-map-tiles-and-tab-data-copy.md) | Open map tiles allowed in the security policy; screen data kept in the browser for the open tab only | 2026-12-13 | Accepted |
| [0028](0028-security-review-follow-ups.md) | Security review follow-ups: imported bank lines filed by someone else, Admin-given HR or posting grants wait 24 hours, invoice links expire and log views, only the owner tags releases | 2026-12-13 | Accepted |
| [0029](0029-release-gate-and-nightly-export.md) | Releases gated on CI and the same hashes on staging (no required PR build check); no staging timer flag; nightly export by a controller-only method (#209) | 2026-12-13 | Accepted |
| [0030](0030-adjustable-roles-after-release-1.md) | Admin-adjustable roles with protected defaults, right after Release 1; money and private permissions stay the owner's (#241) | 2026-12-13 | Accepted |
| [0031](0031-payroll-manual-dashboard-and-file-export.md) | Payroll: manual dashboard and file export and import by default, works with any provider; Gusto or other APIs optional (#256) | 2026-12-13 | Accepted |
| [0032](0032-customer-installs-deploy-like-production.md) | Customer installs are set up and deployed like production: owner-run script, explicit cycles, no CI key (#126) | 2026-12-13 | Accepted |
| [0033](0033-vietnamese-interface-deferred.md) | Vietnamese interface deferred to the final product; the $10-capped translation key applies when it resumes (#269) | 2026-12-14 | Accepted |
| [0034](0034-pay-figures-readable.md) | Per-person pay figures stay readable in the canister and are in the data map; pay rates stay sealed (#291) | 2026-12-14 | Accepted |
| [0035](0035-release-2-plans-oversight-mockups.md) | Release 2 Plans and oversight mockups (boards 31 to 36) approved; build issues #311 to #317 (#310) | 2026-12-14 | Accepted |
| [0036](0036-release-2-books-and-money.md) | Release 2 books and money: mockups 26 to 30 and their rules (intercompany, transfers, eliminations, repeating bills, retainers, checks, suggested rules) | 2026-12-14 | Accepted |
| [0037](0037-ai-ready-and-easy-navigation.md) | Every feature is AI-ready (one guarded core function behind screen, endpoint and Ask) and easy to reach in the app (menu or link, real route, tasks link to where they are acted on) (#334) | 2026-12-14 | Accepted |
| [0038](0038-release-2-access-and-sharing.md) | Release 2 access and sharing mockups (boards 37 to 39) approved; ownership handover: old owner chooses Admin or leave, authenticator code on both sides, app role only (#328) | 2026-12-14 | Accepted |
| [0039](0039-release-2-job-sites-top-up-ask-what-if.md) | Release 2 job sites, automatic cycle top-up and Ask what-if: mockups 40 to 42 | 2026-12-14 | Accepted |
| [0040](0040-staging-candid-break-allowance.md) | Staging may take an owner-approved Candid break until a set time (`build/staging-candid-break-until`); first use for budgets, regions and over-budget alerts (#346) | 2026-12-14 | Accepted |
| [0041](0041-staging-deploys-once-per-phase.md) | Staging deploys once per phase, from the Deploy staging button, not on every merge (#351) | 2026-12-14 | Superseded by 0052 |
| [0042](0042-owners-only-by-handover-with-confirmed-email.md) | Owners only by handover; emails confirmed by a one-time link, required on both sides of a handover and for owner alerts (#369) | 2026-12-14 | Accepted |
| [0043](0043-staff-sign-in-stays-internet-identity.md) | Staff sign in with Internet Identity; invites by text and moving a lost sign-in | 2026-12-14 | Accepted |
| [0044](0044-streamlined-menus-approvals-ask-profile-timeline.md) | Grouped menus, approving from Tasks, Ask side panel, My profile with picture, month in review, recent and pinned, team time timeline (#364); mockups 43 to 49 | 2026-12-14 | Accepted (menu groups updated by 0067) |
| [0045](0045-identity-link-beside-internet-identity.md) | Keep a provider-neutral identity link beside each Internet Identity sign-in ([resilience flow](../design/sign-in-resilience.md)) | 2026-12-14 | Accepted |
| [0046](0046-staff-phone-one-tap-sign-in-and-today.md) | Staff phone: one-tap sign-in, email-locked invites, Today screen, time-off requests (#384); mockups 50 to 51 | 2026-12-14 | Accepted |
| [0047](0047-resend-default-email-company-domain-later.md) | Resend is the email provider: test sender first, company domain later (#398) | 2026-12-14 | Accepted |
| [0048](0048-one-role-per-person.md) | One role per person: invites are for new people, roles change in Access (#407) | 2026-12-14 | Accepted |
| [0049](0049-staff-never-see-icp.md) | Staff never see ICP: provider buttons first, passkey tucked away (#421) | 2026-12-14 | Accepted |
| [0050](0050-several-owners-and-stepping-down.md) | Several owners: co-owners through the handover with a 24-hour wait, any owner removes another or steps down after 24 hours, admins step down; at least one owner and one admin stay (#432) | 2026-12-15 | Accepted |
| [0051](0051-admins-above-owners-for-access-and-setup.md) | Admins above owners for access and setup: Admins add and remove Admins and owners (24-hour waits), owners run money and people, settings hidden from owners while an Admin exists (Integrations excepted by 0066), owners act as Admins when there is none | 2026-12-15 | Accepted |
| [0052](0052-staging-deploys-for-big-updates.md) | Staging deploys when the owner asks or every 20 merges; every merge is validated on a local replica in CI instead (#439) | 2026-12-15 | Accepted |
| [0053](0053-real-scenario-in-the-staging-organization.md) | A real-world scenario (3 companies, 6 places, 24 people, a quarter of activity) kept in the repo as shared test data, run on staging inside the owner's organization by a revocable scenario-runner Admin after development is finished (#430, #431) | 2026-12-15 | Accepted |
| [0054](0054-owner-works-every-company-bank-inbox.md) | The owner can be the second person on any company's bank inbox: `bank.operate` in every company, and posting only inside a bank-inbox step (#435) | 2026-12-15 | Accepted |
| [0055](0055-admin-role-named-global-admin.md) | The Admin role is called Global Admin (vi "Quản trị viên toàn cầu") wherever people see it; the internal id and the Admin menu area keep their names (#447) | 2026-12-15 | Accepted |
| [0056](0056-remote-and-virtual-office-teams.md) | Remote and virtual-office teams: a work-style setting (places, remote, mixed) in setup, remote jobs with a state and their own time zone, Your team by state on Home and in the Monday email, `work_state` in the payroll file (#443) | 2026-12-15 | Accepted |
| [0057](0057-spam-and-abuse-protection.md) | Spam and abuse protection: 60 updates a minute and 3,000 a day per person (dropped for free well past it), the open sign-in, invoice-link and health calls closed to floods, save buttons that lock, and request keys on money saves (#453 to #456) | 2026-12-15 | Accepted |
| [0058](0058-clock-in-check.md) | Places can check who clocks in with Face ID (the app's own passkey) or a photo kept 30 days; off by default, a failed or skipped check never blocks and is flagged "not checked", new phones are flagged, no face matching, no check at clock-out (#444) | 2026-12-15 | Accepted |
| [0059](0059-forgotten-punches.md) | Forgotten clock-ins and outs: no cap (busy days over 6 punches are flagged), a one-minute undo, staff ask for time fixes that a manager approves, automatic clock-out after 12 hours (set by Owners or Global Admins), shift reminders on simple schedules, opt-in location reminders (#459, #460, #461) | 2026-12-15 | Accepted |
| [0060](0060-stay-on-confidential-subnet.md) | Stay on the confidential subnet: cost work happens in code, deploys and timers; by the price list the 7-node SEV subnet costs the same per operation as a 13-node standard one | 2026-12-15 | Accepted |
| [0061](0061-hybrid-icp-and-cloud-later.md) | ICP plus a cloud service as a future direction: trusted records on ICP, volume and AI on a cloud read copy; not built now | 2026-12-15 | Accepted (direction) |
| [0062](0062-staging-scenario-keys-from-the-deploy-key.md) | The staging scenario's people sign with keys derived from the staging deploy key; app sign-ins only, the runner is Admin only by the owner's grant (#431) | 2026-12-15 | Accepted |
| [0063](0063-owner-direct-grants-start-at-once.md) | The owner's direct access grants start at once, Global Admin included; others' Admin, HR and posting grants, invites and sign-in moves still wait 24 hours; the owner is still emailed (#478) | 2026-12-15 | Accepted |
| [0064](0064-phone-notifications-web-push.md) | Shift reminders and "Still working?" also go to phones by web push: the app's VAPID key is made and kept in the canister, opt-in per phone on Me, only known push services, encrypted to the phone (#468, #487) | 2026-12-15 | Accepted |
| [0065](0065-plaid-is-the-bank-feed.md) | Plaid is the bank feed (free Trial, 10 banks); SimpleFIN stays as a backup; Plaid Production still waits for the owner | 2026-12-16 | Accepted |
| [0066](0066-owners-always-see-integrations.md) | Owners always see Integrations (menu and Admin page), even when an Admin exists; Roles and Operations stay hidden per 0051 | 2026-12-16 | Accepted |
| [0067](0067-left-menu-grouped-by-the-work.md) | Left menu grouped by the work like QuickBooks and Xero: Sales, Expenses, Bank, People, Insights (with Plans), Reports, Accounting, with Pinned and Settings at the bottom; mockup board 60 (#529) | 2026-12-16 | Accepted |
| [0068](0068-feature-order-after-staging-review.md) | Feature order after the staging review: review fixes now alongside features; moving people between places (#524) first, then booking (#520); rewards, voice and the outside-assistant connector later (#525) | 2026-12-16 | Accepted |
| [0069](0069-team-hours-and-performance-reviews.md) | Team hours tab (today, this week, this year) under People › Time, and People › Reviews: yearly cycles, self review then manager's 1 to 5 rating in 4 areas, review text encrypted with the HR vetKey; boards 61 and 62 (#534) | 2026-12-16 | Accepted |
| [0070](0070-simpler-sales-and-plans-for-owners.md) | Simpler Sales and Plans for owners: answers first, one button per card; point of sale setup in Settings (#539) | 2026-12-16 | Accepted |
| [0071](0071-consumer-businesses-first.md) | Design for consumer businesses first (retail, salons, nail bars, bars): sales, customers, staff and cash lead; invoices, client sites and hourly billing sit out of the main path | 2026-12-16 | Accepted |
| [0072](0072-moving-people-between-places.md) | Moving people between places: HR at both places or the owner; access moves at local midnight; HR moves Staff and Location manager access with the same role only, the rest goes to the owner; cancel until the first day (#524) | 2026-12-16 | Accepted |
| [0073](0073-map-add-a-business-and-ownership.md) | Map: add a business in two clicks (search, pick, confirm); Owner or Admin ticks "I own or run this business", recorded in the audit trail; Place all from addresses, far-pin flag; setup uses the same search; hover card ranked for consumer businesses | 2026-12-16 | Accepted |
| [0074](0074-interface-polish.md) | Interface polish: Needs you and alerts first on Home, filters every card follows, readable charts, health colors only with data, full width, one control style, row menus and chips, one company picker, Plans as a table; boards 80 to 88 (#572) | 2026-12-16 | Accepted |
| [0075](0075-joining-and-leaving-progress.md) | Joining and leaving: a progress page for every hire and leaver, owners and due dates on each step, templates per job title, held items, licenses (warn only), documents signed on the phone, dated pay changes (HR within the range); boards 89 to 96 (#585) | 2026-12-16 | Accepted |
| [0076](0076-faster-ci-and-merges.md) | Faster CI: PocketIC tests on three runners at once (cargo-nextest); frontend and docs-only PRs skip the backend steps but still build the Wasm and run the browser tests; `main` runs everything after each merge; weekly clean run; Done rows go in their own files under `docs/status/` (#557) | 2026-12-16 | Accepted |
| [0077](0077-shift-requests-and-planning.md) | Shift requests and planning: staff ask for shifts, swap, give away and set availability, approved from Tasks with Remind (every 12 h; automatic after 24 h; owner after 2 business days); week grid with warnings, repeats, confirmations and rules per place; hours only; boards 97 to 101 (#599) | 2026-12-16 | Accepted |
| [0078](0078-tasks-folded-into-needs-you.md) | Tasks folded into Home's Needs you: one list grouped by kind with Approve on the row, a full page at Home › Needs you with filters and bulk approve, no Tasks menu item, /tasks still works; boards 102 to 106 (#607) | 2026-12-16 | Accepted |
| [0079](0079-home-and-tasks-as-free-queries.md) | Home and the Tasks inbox load as free queries (`home_view`, `task_inbox`); approving from Tasks sends the card as shown and the canister refuses it if the amount changed; other approval lists, pay and contact reads stay updates | 2026-12-16 | Accepted |
| [0083](0083-second-person-only-when-there-is-one.md) | A second person checks journals, bank rules, imported bank lines and reconciliations only while a company has two or more people who can work its books; a sole bookkeeper approves their own, marked Self-approved in the audit trail and the CPA package; limits and 24-hour waits stay; board 127 | 2026-12-16 | Accepted |

## Adding or changing a decision

- New decision: copy [template.md](template.md) to the next number, fill it in, add a row above, in the same PR as the change it governs.
- Changed decision: don't rewrite history. Add a new record that says "Supersedes 000N", and set the old one's status to "Superseded by 000M".
- Only the owner approves decisions. Record who approved and when, with a link to where it was approved (PR, issue or doc).

Full design detail: [docs/design/business-os-design.md](../design/business-os-design.md) (snapshot of the [live design doc](https://claude.ai/artifact/RZhUdcj9AdoHucz92G2pNa)). Mockups: [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd).
