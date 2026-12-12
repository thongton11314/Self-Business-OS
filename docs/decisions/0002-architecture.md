# 0002. Architecture: the 16 decisions and the admin portal

- Status: Accepted (locked; changes need a new record and owner approval). Backups #6 and scale #8 amended by [0017](0017-pre-production-review-answers.md)
- Approved: 2026-12-11 by the owner ([design doc, "Architecture decisions"](../design/business-os-design.md#architecture-decisions-approved))

Guiding rule: **anything a business would want to adjust is a setting in the admin portal, not a code change.**

| # | Topic | Decision |
|---|---|---|
| 1 | Legal setup | Each LLC or corporation is its own entity with its own books; consolidated reports across all. Admins add, edit and archive entities and locations |
| 2 | Fiscal year and basis | Per company, calendar year by default. Accrual books with a cash-basis view. Changing it after the first closed period needs the owner and starts at a new year |
| 3 | Time zones | Per company and location; each person can pick a display time zone |
| 4 | Control | Owner controls the app with an offline backup identity. Ownership is transferable: current owner starts, new owner accepts, effective after 72 hours |
| 5 | Hosting costs | Admin portal shows cycles balance, burn, days left, top-up guide; alerts at 90 and 30 days; optional auto top-up |
| 6 | Backups | Status, run now, encrypted export, test restore into staging. RPO 24 hours, RTO 1 day |
| 7 | Retention | Set per record type; financial and payroll records have a 7-year floor that can't be lowered |
| 8 | Scale | Automatic: file storage canisters added as each fills; organization canister watched against ICP limits with early alerts |
| 9 | Uptime | Upgrades pause the app under a minute on Sunday nights, announced in the app first |
| 10 | Environments | Local, staging on ICP with test data, production; production deploys only after owner approval |
| 11 | Code and pipeline | Repo thongton11314/Self-Business-OS; GitHub Actions tests every change and builds releases |
| 12 | Outside services | Integrations page: SimpleFIN, Plaid, Gusto, email; guided steps, Test connection, status; keys write-only |
| 13 | Sensitive staff data | No SSNs collected (Gusto holds SSNs, tax forms, pay bank details). Salary, date of birth, home address encrypted with vetKeys; every view logged |
| 14 | Organizations | Built for many, one canister each; running only the owner's now |
| 15 | Web address | Free icp0.io address now; custom domain later from the admin portal |
| 16 | Audit trail | Every change and denied action recorded (who, when, what); visible to owner and CPA; never editable |

## Admin portal split

| Area | Admin can | Owner only |
|---|---|---|
| Companies and locations | Add, edit, archive; fiscal year and time zone | Change fiscal year after first closed period |
| Hosting health | See cycles, burn, storage; alerts | Fund auto top-up |
| Backups | Status, run, export, test restore in staging | Restore production |
| Retention | Set at or above the legal floor | (floor can't be lowered) |
| Integrations | Connect, test, disconnect | |
| People and roles | Invite, change roles, end access | Grant Admin or Owner |
| Ownership | | Start or accept transfer; manage backup identity |
| Web address | Add a custom domain | |

Canisters: `directory`, `organization` (one per organization), `files`, `frontend`. Detail: [design doc, "Target architecture"](../design/business-os-design.md#target-architecture).
