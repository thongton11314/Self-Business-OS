# Reports: how the design is applied

How the statements (#97) read the design doc's module 11 and review S4. Choices the owner can overturn are marked *choice*.

| Topic | What the code does |
|---|---|
| Source | Every statement reads the running balances (`balance`), never journal lines. On the year-three dataset a three-year P&L for a company costs about 0.18B instructions, the whole organization 0.22B, the balance sheet 0.30B (budget 1B; `benchmarks/organization.md`). |
| Scopes | A location (the company's ledger filtered by that unit), a company, or the whole organization added together, with intercompany eliminations (#298, below). |
| Who sees what | Owner: everything, including combined. Controller, accountant and CPA: the companies they read and their locations. Location manager: their own location only, through a new capability `reports.read` (Read, operate at the location). `report_scopes` lists what each person may open, so the screen never offers a place they'd be denied. |
| Signs | Natural signs: revenue, liabilities and equity as credits; assets and expenses as debits. Negative numbers show in brackets. |
| Balance sheet | As of the end of the chosen month. Earnings not yet closed to retained earnings show as two lines: "Earnings this year" (from the company's fiscal year start) and "Earnings from earlier years" (*choice*: no year-end closing entries; the balance sheet balances without them). |
| Cash flow | Indirect method. Cash is accounts 1000 to 1099 (bank, drawers, petty cash, deposits in transit). Fixed assets 1500 to 1999 are investing; long-term loans 2500 to 2999 and equity are financing; everything else is operating (*choice*: the US template's code blocks). Net change always equals cash at the end minus cash at the start. |
| Cash basis | The P&L can switch to cash basis: revenue minus the rise in receivables (1100) plus the rise in customer deposits (2400); expenses minus the rise in payables (2000, 2010) plus the rise in prepaid expenses (1200). The two adjustments show as their own lines (*choice*: an approximation from balances; exact cash basis would need each line's payment). |
| Drill-down | Each statement line lists the company and account behind it. Clicking a number shows its posted ledger lines (latest 200 per account; Books, General ledger pages further), filtered to the location when the report is for one. Receipts and other attachments join the lines when attachments ship (#80). |
| Empty months | Show "Nothing posted" with zero totals. |

## Combined reports with eliminations (#298)

| Topic | Rule |
|---|---|
| When | Organization scope with two or more companies, P&L and balance sheet (mockup board 28). A company or location report never eliminates |
| Columns | One per company, Eliminations, Combined. Totals are after eliminations |
| Balance sheet | 1400 Due from and 2450 Due to related companies cancel up to the smaller of the two. Any difference (Due from minus Due to) is shown as a warning and stays in the totals |
| P&L | Revenue and expense lines of posted intercompany journals (#297) in the range are taken out per account code, so a management fee one company charges another is neither group revenue nor group cost. Net income doesn't change |
| Cash flow | Not eliminated: intercompany balances are operating items that net out across companies |
| Frozen versions and the CPA package | They are per company, so they keep Due from and Due to as booked; there is no combined frozen version (*choice*) |

