# Staging experience review, 2026-12-16

The owner asked, after the 2026-12-16 staging deploy, for a look at the web app for consistency and responsiveness, and for planned features that are missing. Staging and this review are both at `93ebcd7`.

## How it was checked

Staging sign-in needs the owner's passkey, so the review ran the same commit in the cloud on a local replica loaded with the real-world scenario ([scenario.md](../scenario.md): Lotus Petal, Golden Crumb and Bluebonnet, a quarter of activity), signed in as the owner, the way the browser tests do. Staging's own sign-in page was checked directly. All 32 signed-in routes were captured at 1440 px (desktop), 820 px (tablet) and 390 px (phone), in light mode, and six of them in dark mode, with checks for sideways overflow, heading styles, tab styles and phone tap sizes. No console errors were seen. Nothing was deployed, fixed or spent.

Not covered: other roles' views (the test sign-in is the owner only) and staff phone flows with real clock-ins; worth a pass when the scenario people can sign in on staging.

## Findings

| Priority | Finding | Issue |
|---|---|---|
| P1 | Wide tables break on phones (cut-off buttons, squeezed and lost columns) and push Access review sideways on tablets | #507 |
| P1 | Top bar overlaps on tablets: the organization picker covers Search, the app name wraps | #508 |
| P1 | Long lists have no paging: the Bank inbox shows every line, matched ones too (about 300 rows, 20,000 px on a phone); Bills, Journals and Tasks too | #509 |
| P1 | Books, Journals: Total and Status run together ("$1,562.49Posted") | #510 |
| P2 | Tab rows wrap to 2 or 3 lines on phones; Reports and Admin use button pills instead of the shared tabs | #511 |
| P2 | Compare locations, Plans and Access review titles are plain text; page widths differ (Home and Tasks 768 px, Today 448 px centered, the rest full width) | #512 |
| P2 | Dates in three formats (2026-09-09, 08/30/2026, Dec 16) and money in two | #513 |
| P2 | Many phone tap targets under 32 px (97 on Bills) | #514 |
| P2 | Owner desktop Home is one narrow column; board 7 is a dashboard (KPI row with comparisons, cash outlook, Needs you items, profit by location, customers, mini map); alerts aren't links | #515 |
| P3 | Empty and error states: Sales opens on an unclosed day (all $0), the map shows nothing without a Google key, empty Period field, raw HTTP 502 text, endless Loading | #516 |
| P3 | Team opens on old approved hires with "Move start date" before the directory | #517 |
| P3 | Tasks floods with 24 month-end review reminders, each "7 days late" | #518 |
| P3 | Access review lists the owner's grant twice with nothing to tell them apart | #519 |

Already in hand elsewhere: Integrations missing from the owner's Admin menu (#505), the map search (#501).

## Planned but not built

| Feature | Approved in | Issue |
|---|---|---|
| Booking calendar (menu entry hidden by `CURRENT_RELEASE = 1`) | 0014, board 19 | #520 |
| Rewards, packages and win-back offers | 0014, 0016 | #521 |
| Connector for the owner's own Claude or ChatGPT | 0015 | #522 |
| Ask by voice | design module 17 (Release 1) | #523 |
| Transfers between locations and companies | design module 5 | #524 |

Order and the open scope and security questions are in the owner decision #525.

## Data notes from the scenario

Labor shows $0.00 on every location and the P&L has no wages line, because the scenario doesn't run payroll. Worth adding a pay period to the scenario so Home's labor numbers are exercised.

## Screenshots

![Phone tables](staging-review-2026-12-16/01-phone-tables.png)
![Tablet header and Access review overflow](staging-review-2026-12-16/02-tablet-header-and-overflow.png)
![Bank inbox length, desktop and phone](staging-review-2026-12-16/03-bank-inbox-length.png)
![Journals Total and Status](staging-review-2026-12-16/04-books-total-status.png)
![Page widths: Home, Tasks, Today, Plans](staging-review-2026-12-16/05-page-widths.png)
![Phone tab rows](staging-review-2026-12-16/06-phone-tab-rows.png)
![Owner Home on desktop](staging-review-2026-12-16/07-owner-home-desktop.png)
![Empty states: Sales and Locations](staging-review-2026-12-16/08-empty-states.png)
![Team opens on Hiring](staging-review-2026-12-16/10-team-hiring-first.png)
![Tasks reminders](staging-review-2026-12-16/11-tasks-flood.png)
![Dates on a phone](staging-review-2026-12-16/12-coming-up-dates-phone.png)
![Small phone tap targets](staging-review-2026-12-16/13-phone-small-targets.png)
