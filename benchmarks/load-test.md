# Load test: 500 people, one working day

From `tests/integration/tests/load.rs` on PocketIC (charges like a 13-node application subnet). Refresh with `UPDATE_LOAD_TEST=1` (see the file header). How to read it: [icp-playbook.md](../docs/icp-playbook.md#5-measuring-cost).

People: 500 (10 locations, 487 staff, 10 managers, owner, HR, accountant). Update calls: 1654; queries (free): 1046. Cycles burned by the day: 33,664,100,248. Instructions in update calls: 20,095,111,458 (average 12,149,402 per call).

| Update method | Calls | Errors | Average instructions | Max | Share of instructions |
|---|---:|---:|---:|---:|---:|
| `clock_out` | 487 | 0 | 13,215,984 | 15,475,425 | 32% |
| `clock_in` | 487 | 0 | 12,269,447 | 14,067,252 | 30% |
| `tasks` | 500 | 0 | 9,558,945 | 11,045,159 | 24% |
| `approve_claim` | 49 | 0 | 22,308,257 | 26,340,608 | 5% |
| `save_claim` | 49 | 0 | 13,763,402 | 15,100,241 | 3% |
| `submit_claim` | 49 | 0 | 13,482,010 | 14,717,921 | 3% |
| `home` | 13 | 0 | 24,510,384 | 35,549,032 | 2% |
| `claims_to_review` | 10 | 0 | 8,639,353 | 38,205,528 | 0% |
| `timesheets_to_approve` | 10 | 0 | 7,107,468 | 7,577,101 | 0% |

Background work over the next 24 hours with nobody signed in (timers, ticked every 15 minutes): 7,711,079,887 cycles.
