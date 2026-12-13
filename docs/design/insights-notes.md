# Insights notes (#99)

Owner insights from [decision 0013](../decisions/0013-owner-insights-and-growth.md) and mockup boards 13 to 15. No migration: everything is read from the books, past-years upload, point-of-sale orders and time entries.

## Endpoint

`insights(scope, to_period)` is a query. `scope` is the same `ReportScopeKey` as Reports, so access is the same: `ledger.read` on the scope (owner and controller see everything; a location manager sees only their location). It returns 48 months ending at `to_period`.

## Figures

| Figure | Source |
|---|---|
| Monthly revenue, expense, labor | Posted balances (revenue and expense accounts; labor is 6000 to 6030). Months with no books but a past-years upload use the upload and are marked `imported`. Books win for any month that has both. |
| Year rows | Sum of the months; customers are distinct point-of-sale customers (imported years use the upload's last count); staff are distinct people with time entries. |
| Run rate | Last 3 complete months × 4, for revenue and profit. Trailing 12 and prior 12 months. Cash is accounts 1000 to 1099. Loans owed (organization scope only) is the open balance of active loans. |
| Growth | Last 12 versus prior 12 months, per location (including imported months) and per business line (tags; organization or entity scope only). "New" when the prior 12 had no revenue. |
| ROI | Invested is net debits to fixed-asset accounts 1500 to 1589. Returned is cumulative profit since the first month with activity. Paid back is the first month where returned ≥ invested. Business lines use tag balances. |

## Screen

Reports and insights › Insights, with tabs Trends, Run rate, Programs and ROI. Charts use ECharts 6 (SVG renderer), lazy-loaded so it stays out of the main bundle. Imported months are shaded and the chart's text alternative says how many months came from the upload. Growth per year compounds full years only and says "Needs two full years" with less data.

## Not in this change

What-if simulation and programs ROI (Release 2). Growth by job title. Customers and loyalty is #94.
