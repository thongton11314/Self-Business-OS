# 0067. Left menu grouped by the work, settings at the bottom

- Status: Accepted. Mockup board 60 approved by the owner on 2026-12-16 in the project thread ("Approve, build it")
- Approved: 2026-12-16 by the owner, in the project thread (decision card "How should we arrange the left menu?", option "Regroup like QuickBooks and Xero"), recorded on #529
- Settings row amended by [0102](0102-settings-one-job-per-tab.md): a Settings home and 12 tabs, one job each
- Updates [0044](0044-streamlined-menus-approvals-ask-profile-timeline.md) Q1 (grouped menus). Phone bars stay as in [0016](0016-design-review-answers.md)

## Decision

The desktop menu is grouped by the work, as QuickBooks Online and Xero do:

| Group | Holds | Who |
|---|---|---|
| Home, Tasks | as today | everyone with a desktop menu |
| Sales | Today, Customers, Invoices, Booking (when built) | owner, managers |
| Expenses | Bills, Vendors, Claims, Petty cash (managers: Claims, Petty cash) | owner, managers, finance |
| Bank | Inbox, Accounts and feeds, Reconcile | roles that read the bank |
| People | Team, Time and schedule, Payroll, Hiring | owner, HR, managers (no Payroll) |
| Insights | Overview, Dashboards, Compare locations (now Directives and reviews, [0097](0097-insights-without-compare-locations.md)), Map, Plans | owner, managers |
| Reports | Statements, Month end, CPA package | owner, managers, finance, CPA |
| Accounting | Accounts, Journals, Periods | finance roles, owner, CPA (Books) |
| Pinned (bottom) | up to 5 starred screens | everyone |
| Settings (bottom) | Business setup, Integrations, Invitations, Roles and access, Access review, Dashboards builder, Operations, Audit trail, Ownership | owner and Global Admin, per 0051 and 0066 |

Only the group in use is open. Addresses don't change; breadcrumbs name the new group. Mockup: board 60 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt).

## Why

The 2026-12-16 staging review ([staging-review-2026-12-16.md](../design/staging-review-2026-12-16.md), #529) found that owners and managers had no Expenses entry, "Bills and invoices" mixed money in and out, Admin showed 2 of its 9 pages, Plans stood apart from Insights, and the always-open 21-line menu pushed Admin off a laptop screen. QuickBooks (Banking at the top; Sales, Expenses, Accounting), Xero (Sales and Purchases split, one settings place) and Toast (time and scheduling inside Team) group the same way, so owners and their accountants already know it.

## Rejected alternatives

- B, small fix only (add Expenses, split bills from invoices, list Admin pages, collapse groups): fixes the symptoms but keeps Money and Admin as catch-alls.
- C, no change.

## Consequences

- Board 60 is approved; the build issue changes `menuGroups` in `frontend/src/nav/menus.ts`, the breadcrumbs and More on phones, with Vietnamese labels.
- Bills and invoices splits into two screens or two entry points onto the same tabs; routes like `/bills?tab=invoices` keep working.
- Role menus stay shaped by grants (0016, 0051); tests in `menus.test.ts` cover each role.
