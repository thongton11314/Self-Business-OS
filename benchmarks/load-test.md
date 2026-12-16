# Load test: 500 people, one working day

From `tests/integration/tests/load.rs` on PocketIC (charges like a 13-node application subnet). Refresh with `UPDATE_LOAD_TEST=1` (see the file header). How to read it: [icp-playbook.md](../docs/icp-playbook.md#5-measuring-cost).

People: 500 (10 locations, 487 staff, 10 managers, owner, HR, accountant). Update calls: 1141; queries (free): 1559. Cycles burned by the day: 27,147,553,913. Instructions in update calls: 16,745,850,621 (average 14,676,468 per call).

| Update method | Calls | Errors | Average instructions | Max | Share of instructions |
|---|---:|---:|---:|---:|---:|
| `clock_out` | 487 | 0 | 14,704,554 | 16,744,665 | 43% |
| `clock_in` | 487 | 0 | 14,200,623 | 16,103,130 | 41% |
| `approve_claim` | 49 | 0 | 23,076,452 | 26,702,533 | 7% |
| `save_claim` | 49 | 0 | 14,490,474 | 15,953,486 | 4% |
| `submit_claim` | 49 | 0 | 13,766,127 | 15,157,412 | 4% |
| `claims_to_review` | 10 | 0 | 8,752,270 | 39,023,242 | 1% |
| `timesheets_to_approve` | 10 | 0 | 6,618,677 | 7,860,623 | 0% |

Background work over the next 24 hours with nobody signed in (timers, ticked every 15 minutes): 13,134,131,482 cycles.
