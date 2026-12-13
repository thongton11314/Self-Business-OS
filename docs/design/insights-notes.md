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

## Customers and loyalty (#94)

`customer_loyalty(scope)` (query) and `export_at_risk_customers(scope)` (update, so the audit entry is kept) take the same scope as Reports. Both need `customers.contact` at the scope or above it: a location manager for their location, the owner everywhere; staff, controllers and accountants are refused. A visit is one customer on one business day; erased customers are left out. Definitions follow the design doc ("Loyalty measures"):

| Measure | Definition |
|---|---|
| Repeat rate | Of customers who visited 91 to 180 days ago, the share who came back within 90 days of that visit; the same a year earlier for comparison. |
| Visits per customer | Visits in the last 365 days ÷ customers with a visit then. |
| Average sale | Every point-of-sale sale in the last 365 days, with or without a customer. |
| Lifetime value | All-time spend ÷ customers, since each one's first visit. |
| New versus returning | Per month for the last 12; new when the first visit in scope was that month. |
| At risk | At least 3 visits and more than twice the usual gap (median days between visits) since the last one, within the last year. Three cancellations in a row joins with booking in Release 2. |

**Daily figures (migration 32).** Reading every sale on each request cost 7.4B instructions for the organization at year-three size (8,000 customers, 200,000 sales), over the 1B screen budget. So the hourly timer works the figures out once a day for the organization, each company and each active office or location, and stores them in `loyalty_metric`, `loyalty_month`, `loyalty_at_risk` and `customer_year` (distinct customers per calendar year, which Insights' year-over-year table now reads too). Each run starts another scope only while the message is under 15B instructions; the whole organization is about 10B, so a large organization finishes over a few hourly runs. Screens then cost about 0.2B. Before the first run a screen works the figures out live and says so. Today's sales show the next day. Names are read from the customer record when shown, so an erased customer drops out at once.

The screen lists the top 200 at-risk customers by lifetime spend; the export has them all, with contact details and marketing consent, as a CSV whose cells can't run as spreadsheet formulas. Each export writes `customers.at_risk_export` on the scope's node with the count (no contact values).

## Not in this change

What-if simulation and programs ROI (Release 2). Growth by job title. Rewards and win-back offers (Release 2).
