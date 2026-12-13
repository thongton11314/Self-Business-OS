# Month-end versions, CPA package and sales tax (#98)

Design doc module 11 ("frozen month-end versions with owner sign-off", "CPA package as PDF and Excel, downloaded or shared by expiring link") and decision [0016](../decisions/0016-design-review-answers.md) (sales tax by state and location from point-of-sale data). Code: `bos_core::report_versions` and `bos_core::package`, migration 27 `report_versions` (tables `report_version`, `report_version_line`, `report_version_total`, `report_version_tax`), Candid types in `report_versions_api.rs`, screens in `frontend/src/reports/MonthEnd.tsx` (Reports, "Sales tax" and "Month-end and CPA package").

## Rules

| Rule | How |
|---|---|
| When a version is made | Hard closing a month (the sign-off in `period::hard_close`: a controller or the owner, never the soft closer) copies the month's numbers into a new version in the same transaction. Who signed and when are kept. |
| What it holds | The month's P&L and fiscal-year-to-date P&L on the company's basis, the balance sheet at month end, the month's cash flow, and sales tax collected by state and location. Plus a SHA-256 over the numbers, printed in the package. |
| Never changes | Database triggers refuse every update and delete on the four tables. A month reopened and closed again gets version 2; version 1 stays and shows as superseded. |
| Who reads | Anyone with `ledger.read` at the company: accountant, controller, owner, and a CPA whose grant hasn't ended. A CPA grant always has an end date, and past it every call is denied. |
| Package | Built from a version on request as a PDF (US Letter, text only) or an Excel workbook (.xlsx), with no extra crates. The same version always gives the same bytes. It comes in 1 MB parts with the whole file's SHA-256, which the browser checks. Each download is audited (`report.package_download`). |
| Sharing | "Share by link" stores the PDF and workbook with the company as documents (files #79) and makes a 7-day share link (#80), so expiry, revoking and the download log come from share links. |
| Sales tax | From `pos_entry` (Square and file imports): net sales (collected less tax and tips) and tax for each location of the company in the month, by the day the sale belongs to. The live report is in Reports for book or sales readers. Filing stays with the CPA. |

## Choices made (reversible)

- The state comes from the last two-letter US state code in the location's typed address ("Houston, TX 77002" → TX). A location without one shows "No state". A state field can come with map search later.
- The sign-off that freezes a version is the existing hard close (`period.signoff`: controller or owner). No separate owner button, because hard close already needs four eyes.
- The package is generated on demand from the frozen rows instead of storing files. The rows can't change, so the files can't either, and nothing large is kept in the canister.
- Amounts in the workbook are numbers in dollars (format `#,##0.00`), so the CPA can add them up.
