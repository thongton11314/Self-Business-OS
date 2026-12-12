# Organization canister benchmarks

Instructions per scenario on the year-three dataset (seed 20261212), from
`tests/integration/tests/benchmarks.rs`. CI compares each run with this file;
refresh it with `UPDATE_BENCHMARKS=1` when a change moves the numbers on purpose.

| Scenario | Instructions | Budget |
|---|---:|---|
| `noop` | 98,071,214 | query, under 1B |
| `trial_balance.company.year` | 136,069,215 | query, under 1B |
| `trial_balance.company.three_years` | 160,200,055 | query, under 1B |
| `trial_balance.location.three_years` | 126,871,809 | query, under 1B |
| `list_journals.first_page` | 381,983,187 | query, under 1B |
| `list_journals.posted.deep_page` | 322,499,696 | query, under 1B |
| `get_journal` | 101,236,908 | query, under 1B |
| `list_accounts` | 99,397,694 | query, under 1B |
| `list_nodes.owner` | 100,648,604 | query, under 1B |
| `list_grants.root` | 105,121,929 | query, under 1B |
| `authorize.staff` | 95,336,988 | query, under 1B |
| `audit.count` | 82,523,856 | query, under 1B |
| `create_journal` | 105,962,273 | write, under 4B |
| `approve_journal.posts` | 104,769,554 | write, under 4B |
| `grant_access` | 100,748,715 | write, under 4B |
| `canary.trial_balance_from_journal_lines` | 1,957,836,763 | canary, must exceed 1B |
