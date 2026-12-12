# Organization canister benchmarks

Instructions per scenario on the year-three dataset (seed 20261212), from
`tests/integration/tests/benchmarks.rs`. CI compares each run with this file;
refresh it with `UPDATE_BENCHMARKS=1` when a change moves the numbers on purpose.

| Scenario | Instructions | Budget |
|---|---:|---|
| `noop` | 97,751,570 | query, under 1B |
| `trial_balance.company.year` | 137,113,387 | query, under 1B |
| `trial_balance.company.three_years` | 160,600,094 | query, under 1B |
| `trial_balance.location.three_years` | 128,633,220 | query, under 1B |
| `statement.pnl.company.year` | 143,095,234 | query, under 1B |
| `statement.pnl.company.three_years` | 179,997,660 | query, under 1B |
| `statement.pnl.location.three_years` | 140,947,030 | query, under 1B |
| `statement.pnl.organization.three_years` | 224,025,798 | query, under 1B |
| `statement.balance_sheet.organization` | 302,940,985 | query, under 1B |
| `statement.cash_flow.company.year` | 232,758,598 | query, under 1B |
| `general_ledger.account.first_page` | 116,786,234 | query, under 1B |
| `list_journals.first_page` | 381,163,258 | query, under 1B |
| `list_journals.posted.deep_page` | 322,959,634 | query, under 1B |
| `get_journal` | 102,197,178 | query, under 1B |
| `list_accounts` | 100,836,219 | query, under 1B |
| `list_nodes.owner` | 100,106,743 | query, under 1B |
| `list_grants.root` | 104,555,945 | query, under 1B |
| `authorize.staff` | 96,457,654 | query, under 1B |
| `audit.count` | 84,284,676 | query, under 1B |
| `create_journal` | 108,280,188 | write, under 4B |
| `approve_journal.posts` | 104,930,659 | write, under 4B |
| `grant_access` | 99,870,644 | write, under 4B |
| `canary.trial_balance_from_journal_lines` | 1,957,664,866 | canary, must exceed 1B |
