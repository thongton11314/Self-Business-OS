# Organization canister benchmarks

Instructions per scenario on the year-three dataset (seed 20261212), from
`tests/integration/tests/benchmarks.rs`. CI compares each run with this file;
refresh it with `UPDATE_BENCHMARKS=1` when a change moves the numbers on purpose.

| Scenario | Instructions | Budget |
|---|---:|---|
| `noop` | 2,326,554 | query, under 1B |
| `trial_balance.company.year` | 60,685,338 | query, under 1B |
| `trial_balance.company.three_years` | 85,379,176 | query, under 1B |
| `trial_balance.location.three_years` | 50,858,803 | query, under 1B |
| `statement.pnl.company.year` | 66,935,298 | query, under 1B |
| `statement.pnl.company.three_years` | 104,548,680 | query, under 1B |
| `statement.pnl.location.three_years` | 63,577,846 | query, under 1B |
| `statement.pnl.organization.three_years` | 151,490,297 | query, under 1B |
| `statement.balance_sheet.organization` | 228,698,841 | query, under 1B |
| `statement.cash_flow.company.year` | 156,400,191 | query, under 1B |
| `general_ledger.account.first_page` | 42,015,716 | query, under 1B |
| `list_journals.first_page` | 311,067,228 | query, under 1B |
| `list_journals.posted.deep_page` | 249,733,188 | query, under 1B |
| `get_journal` | 26,607,569 | query, under 1B |
| `list_accounts` | 25,150,685 | query, under 1B |
| `list_nodes.owner` | 25,258,483 | query, under 1B |
| `list_grants.root` | 45,825,211 | query, under 1B |
| `authorize.staff` | 18,859,348 | query, under 1B |
| `audit.count` | 3,425,151 | query, under 1B |
| `home.owner` | 105,446,715 | query, under 1B |
| `insights.organization` | 355,094,539 | query, under 1B |
| `insights.location` | 59,646,865 | query, under 1B |
| `tasks.inbox` | 39,102,602 | query, under 1B |
| `dashboard.owner` | 341,889,153 | query, under 1B |
| `loyalty.organization` | 91,752,080 | query, under 1B |
| `loyalty.location` | 56,127,497 | query, under 1B |
| `loyalty.refresh.organization` | 10,100,031,981 | timer step, under 20B |
| `sales_range.organization.day` | 100,802,648 | query, under 1B |
| `sales_range.organization.month` | 462,784,137 | query, under 1B |
| `create_journal` | 45,022,199 | write, under 4B |
| `approve_journal.posts` | 37,768,047 | write, under 4B |
| `grant_access` | 31,954,243 | write, under 4B |
| `canary.trial_balance_from_journal_lines` | 1,839,952,897 | canary, must exceed 1B |
