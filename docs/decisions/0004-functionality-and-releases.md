# 0004. Functionality and release scope

- Status: Accepted (data import amended by [0013](0013-owner-insights-and-growth.md); AI assistant module added by [0015](0015-ai-assistant.md); sales tax report (Release 1) and shift schedules (Release 2) added by [0016](0016-design-review-answers.md); module 7's B2B customer scope superseded by [0014](0014-b2c-customers.md), invoicing for the occasional business customer stays)
- Approved: 2026-12-11 by the owner ([design doc, "Functionality list"](../design/business-os-design.md#functionality-list-approved-2026-12-11))

Business: a US service business with several locations and 100+ staff in any US state. Responsive website, no native app. No data importer: start fresh with opening balances.

| Release | Milestone | Modules |
|---|---|---|
| Release 1 | `Release 1` | Platform and admin portal, sign-in and accounts, organization, roles and access, people and HR, time and expenses, clients and invoices, vendors and bills, bank, books, reports and CPA package, dashboards and alerts (incl. locations map, Monday digest), tasks, audit and files |
| Release 2 | `Release 2 Payroll` | Payroll via Gusto (staff pay stubs in the app), plans (budgets, budget vs actual, cash forecast) |
| Release 3 | `Release 3 Vietnamese UI` | Vietnamese interface (translation Action with cached strings) |

The per-module detail of what is in each release is in the design doc's numbered module sections. Payroll uses Gusto Plus rather than in-app tax calculation (no multi-state tax liability).
