# Load test: 500 people, one working day

From `tests/integration/tests/load.rs` on PocketIC (charges like a 13-node application subnet). Refresh with `UPDATE_LOAD_TEST=1` (see the file header). How to read it: [icp-playbook.md](../docs/icp-playbook.md#5-measuring-cost).

People: 500 (10 locations, 487 staff, 10 managers, owner, HR, accountant). Update calls: 1654; queries (free): 1046. Cycles burned by the day: 34,736,129,252. Instructions in update calls: 21,523,096,687 (average 13,012,754 per call).

| Update method | Calls | Errors | Average instructions | Max | Share of instructions |
|---|---:|---:|---:|---:|---:|
| `clock_out` | 487 | 0 | 14,150,913 | 16,320,959 | 32% |
| `clock_in` | 487 | 0 | 13,802,424 | 15,579,961 | 31% |
| `tasks` | 500 | 0 | 9,778,055 | 11,241,734 | 23% |
| `approve_claim` | 49 | 0 | 23,007,978 | 27,096,667 | 5% |
| `save_claim` | 49 | 0 | 14,286,104 | 15,360,287 | 3% |
| `submit_claim` | 49 | 0 | 13,495,551 | 14,820,307 | 3% |
| `home` | 13 | 0 | 28,234,685 | 39,290,697 | 2% |
| `claims_to_review` | 10 | 0 | 8,720,546 | 38,589,241 | 0% |
| `timesheets_to_approve` | 10 | 0 | 7,784,468 | 8,095,014 | 0% |

Background work over the next 24 hours with nobody signed in (timers, ticked every 15 minutes): 7,800,206,415 cycles.
