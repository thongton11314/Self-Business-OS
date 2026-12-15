# Load test: 500 people, one working day

From `tests/integration/tests/load.rs` on PocketIC (charges like a 13-node application subnet). Refresh with `UPDATE_LOAD_TEST=1` (see the file header). How to read it: [icp-playbook.md](../docs/icp-playbook.md#5-measuring-cost).

People: 500 (10 locations, 487 staff, 10 managers, owner, HR, accountant). Update calls: 1654; queries (free): 1046. Cycles burned by the day: 37,599,162,395. Instructions in update calls: 24,288,757,636 (average 14,684,859 per call).

| Update method | Calls | Errors | Average instructions | Max | Share of instructions |
|---|---:|---:|---:|---:|---:|
| `clock_in` | 487 | 0 | 19,755,649 | 21,669,987 | 40% |
| `clock_out` | 487 | 0 | 13,766,212 | 15,873,838 | 28% |
| `tasks` | 500 | 0 | 9,983,895 | 11,239,316 | 21% |
| `approve_claim` | 49 | 0 | 23,062,228 | 26,456,185 | 5% |
| `save_claim` | 49 | 0 | 13,951,144 | 15,950,254 | 3% |
| `submit_claim` | 49 | 0 | 13,758,024 | 15,089,998 | 3% |
| `home` | 13 | 0 | 24,956,528 | 35,762,302 | 1% |
| `claims_to_review` | 10 | 0 | 8,325,552 | 38,093,007 | 0% |
| `timesheets_to_approve` | 10 | 0 | 7,617,431 | 7,854,915 | 0% |

Background work over the next 24 hours with nobody signed in (timers, ticked every 15 minutes): 7,706,565,112 cycles.
