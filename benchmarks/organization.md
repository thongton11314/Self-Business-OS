# Organization canister benchmarks

Instructions per scenario on the year-three dataset (seed 20261212), from
`tests/integration/tests/benchmarks.rs`. CI compares each run with this file;
refresh it with `UPDATE_BENCHMARKS=1` when a change moves the numbers on purpose.

| Scenario | Instructions | Budget |
|---|---:|---|
| `noop` | 114,164,926 | query, under 1B |
| `trial_balance.company.year` | 152,061,314 | query, under 1B |
| `trial_balance.company.three_years` | 183,982,959 | query, under 1B |
| `trial_balance.location.three_years` | 144,301,084 | query, under 1B |
| `list_journals.first_page` | 397,368,061 | query, under 1B |
| `list_journals.posted.deep_page` | 339,439,931 | query, under 1B |
| `get_journal` | 114,033,376 | query, under 1B |
| `list_accounts` | 110,511,916 | query, under 1B |
| `list_nodes.owner` | 111,364,293 | query, under 1B |
| `list_grants.root` | 124,153,746 | query, under 1B |
| `authorize.staff` | 104,936,689 | query, under 1B |
| `audit.count` | 91,203,831 | query, under 1B |
| `create_journal` | 119,141,896 | write, under 4B |
| `approve_journal.posts` | 117,010,323 | write, under 4B |
| `grant_access` | 111,402,189 | write, under 4B |
| `canary.trial_balance_from_journal_lines` | 1,951,315,949 | canary, must exceed 1B |
