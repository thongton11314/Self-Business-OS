# 0044. Streamlined menus, approving from Tasks, Ask side panel, My profile and team time timeline

- Status: Accepted. Mockup boards 43 to 49 approved by the owner on 2026-12-14 in the project thread ("Approve"), closing #380
- Approved: 2026-12-14 by the owner, in the project thread ("Approve", confirmed as all six answers on #364 as recommended)
- Updates [0016](0016-design-review-answers.md) (role menus); builds on [0015](0015-ai-assistant.md) (Ask is read-only) and [0037](0037-ai-ready-and-easy-navigation.md)

## Decision

The six questions on #364, each answered as recommended:

| # | Topic | Answer |
|---|---|---|
| Q1 | Menus | One desktop menu grouped by what you do: Home, Tasks, Insights (Dashboards, Compare locations, Map as tabs), Plans, Sales, People (Team, Time, Payroll, Hiring), Money (Bank, Bills and invoices, Books; only roles that can read them), Reports, Admin (setup, access, integrations, operations, audit). Phone bars stay as in 0016. Old addresses keep working. |
| Q2 | Approve from Tasks | Approve and Send back on each approval in Tasks, with the receipt or bill on the card; swipe on phones. Same guarded actions, limits and audit as the screens. |
| Q3 | Ask from any screen | ⌘K (or the Ask button) opens Ask as a side panel that knows the screen and its filters. Still read-only. On phones it stays full screen. |
| Q4 | My profile | A My profile page for every user, the owner included. Anyone not in the directory gives a name and contact at first sign-in and is added. Everyone can set a profile picture (shrunk in the browser to about 50 KB, kept in the files canister, seen only by people who can already see that person), shown in the top bar, people lists, Tasks and comments. Contact fields follow 0042 and 0043. |
| Q5 | Additions | A1 Month in review (a plain-language one-page summary by Ask when a month is signed off, within the Ask spend limit) and A3 Recent and pinned screens on Home and in Search now. A2 scheduled report emails later. |
| Q6 | Team time timeline | A Timeline tab on Time for owner, HR and managers: day or week, one row per person with clock-in to clock-out bars by place, flags for missed clock-outs, edits and overtime, totals, filters, CSV export; a "Who worked when" dashboard widget and an Ask tool. Staff see only their own. No app sign-in history. |

Mockups: boards 43 to 49 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt), approved 2026-12-14 (#380). Work: #386 menus, #387 approve from Tasks, #388 Ask side panel, #389 My profile, #390 team time timeline, #391 recent and pinned, #392 month in review.

## Why

The 2026-12-14 experience review ([ux-review-2026-12-14.md](../design/ux-review-2026-12-14.md)) found screens with no menu place, approvals that take several screens, and Ask cut off from the screen in use. The owner also asked for a profile with a picture and for a history of when staff clocked in and out.

## Rejected alternatives

- Q1 B (only add Plans and People) and C (no change): screens stay hidden behind Admin.
- Q2 B, Q3 B: later or never; both were already approved UX ideas or recommended.
- Q4 B (owner added to the directory, no picture), C (no change).
- Q6 B (a list only), C (no change); app sign-in history: the audit trail and Access review already cover it.

## Consequences

- Release 2 gains the work in #364's answers, one issue per screen (#386 to #392).
- Menus: `menuGroups` in `frontend/src/nav/menus.ts` (#386). Screens keep their addresses, so old links still work; breadcrumbs name the group (People ›, Insights ›).
- The profile picture is new personal data: the data map and privacy notes are updated in the same PR that adds it.
- Month in review spends within the Ask limit the owner set; no new spending.
