# Payroll notes

Release 2 payroll follows [decision 0031](../decisions/0031-payroll-manual-dashboard-and-file-export.md): Business OS prepares and checks payroll, the owner's payroll provider (Gusto or any other) pays, files taxes and holds bank details. Mockup board 25 has the three steps: review and approve, export for the provider, import the results.

## Pay periods and the dashboard (#259)

| Topic | How it works |
|---|---|
| Schedule | One per company: weekly or every two weeks (from a first day the owner picks), twice a month (1st to 15th, 16th to month end) or monthly. Only approved periods are stored; open ones are worked out from the schedule. Changing the schedule keeps approved periods; a new period may not overlap one. |
| What counts | Time at the company's places on approved timesheets, in the period of the local day the work started (the place's time zone), like timesheets. Cash tips entered at clock-out. |
| Overtime | Time over 40 hours in the person's week (Monday to Sunday) at the company, split in clock order. A week that crosses two periods keeps its overtime in the later entries. |
| Waiting | A person and place week that is not submitted, waits for a manager or the owner, was sent back, or is still clocked in. |
| Approving | The owner (`payroll.approve`), only after the period's last day. Refused while anything waits, unless those people are left out; their time is paid in the next period. Periods are approved in order. Approving stores each line (person, place, regular, overtime, tips), so the export and import use what was approved. Audited as `payroll.approve`. |
| Carried forward | A period also shows changes to approved periods from the last 120 days: time fixed after a reopened timesheet, or left out earlier. It is the live total for that period minus what has been paid for it, so each change is paid once. Lines can be negative. |
| Who sees it | The owner and HR managers (`payroll.read`). Pay rates and salaries stay sealed with vetKeys; payroll never reads them. |

Left for follow-ups (#259's scope), now filed: time off (#275), per-person pay changes in the "Changes this period" column (#276), the estimated gross on board 25 (#277), and paid in cash or split pay (#278). The import is #261, pay stubs #262.

## Export (#260)

| Topic | How it works |
|---|---|
| Who | The owner downloads (`payroll.approve`). HR managers and the owner set provider employee IDs (`people.manage`); the export step lists everyone paid in the period with their ID. Each ID belongs to one person at the company; nobody but the owner changes their own; the owner is emailed when someone else changes one, and a register row whose ID two people hold is refused (#294). |
| Provider IDs | One per person per company (`payroll_provider_id`), up to 40 characters. The export is refused, naming the people, until everyone paid has one. |
| Gusto layout | Columns `Last_name, First_name, Gusto_employee_id, Regular_hours, Overtime_hours, Double_overtime_hours, cash_tips`, one row per person (places and carried-forward lines summed). The names follow Gusto's payroll CSV template as third-party docs list it; Gusto's own template also has SSN, title, bonus and other columns, which are left out (no tax IDs). Names are split at the last space. Check the first upload against the template Gusto offers, and switch to the standard layout and Gusto's column mapping if it differs. |
| Standard layout | `provider_employee_id, name, location, pay_type, hours, amount, period_start, period_end, worked_in_period_start`, one row per person, place and pay type (`regular`, `overtime` hours; `cash_tips` amount). A carried-forward correction has an earlier `worked_in_period_start` and can be negative. |
| Work state | Both layouts end with `work_state` ([0055](../decisions/0055-remote-and-virtual-office-teams.md)): a remote job's state, else the state in the place's address (the head office's for a company-wide job), blank when neither is known. Gusto has one per person (from their current job); the standard layout one per line. Map or ignore it on the first upload. |
| Format | CSV with CRLF line ends. Hours with two decimals (rounded to the hundredth), dollars with two. Text cells are quoted when they hold a comma, quote or line break, and a leading `=`, `+`, `-`, `@` or tab gets a `'` so spreadsheets don't run it. |
| Audit | Each download is `payroll.export` (the file's digest), each ID change `payroll.provider_id`, and "I've submitted payroll" `payroll.submitted`, which marks the period exported. |


## Time off (#275)

| Topic | How it works |
|---|---|
| Who | The owner (`payroll.approve`) or an HR manager (`people.manage`) adds and removes time off. Payroll readers see it on the dashboard. |
| What | Per person: vacation, sick or holiday hours, from a quarter hour to 200 hours an entry, with an optional one-line note of up to 200 characters (the form asks for no medical details). Several entries for one person add up. Up to 2,000 entries a period. Only for someone with a job at the company. |
| When | Only while the period is open. Once it is approved its time off is locked, like its lines. |
| Export | Gusto layout: `Vacation_hours`, `Sick_hours` and `Holiday_hours` columns, after `cash_tips`, one row per person (a person with only time off gets a row too). The names are a guess like the rest of the layout; match them to the policies in Gusto on the first upload. Standard layout: rows with pay type `vacation`, `sick` or `holiday`, hours, and no location (the provider pays it at the person's job). Everyone with time off needs a provider employee ID. |
| Not here | Requests from staff, approvals of requests, balances and accruals: the provider tracks balances. The register import's hours check still compares worked hours only, so a register whose hours column includes time off shows an hours difference to read past. |
| Audit | `payroll.time_off` and `payroll.time_off_remove`. |


| Topic | How it works |
|---|---|
| Who | The owner imports and posts (`payroll.approve`). The owner and HR managers read the import and its differences (`payroll.read`). |
| When | Only for a period marked "I've submitted payroll" (status exported). |
| File | The provider's payroll register as a CSV or Excel file, read in the browser (20 MB at most, 2,000 rows). The columns are guessed from the headers and can all be changed: employee ID, gross pay, employee taxes, deductions, employer taxes and net pay, plus cash tips, paycheck (card) tips, reimbursements, the part paid in cash, hours and the pay period dates if the file has them. Rows with no employee ID and totals rows are skipped. For Gusto, the guide is the payroll journal report grouped by employee. Its exact headers weren't confirmed, so check the first import's mapping. |
| Checks (refused) | Every employee ID must belong to someone at the company (#260). A row's pay period dates, when present, must match the period. Amounts must be from $0 to $10 million. Cash pay can't exceed net pay. Per person, gross pay less cash tips, taxes and deductions, plus reimbursements, must equal net pay within 2 cents (a wrong mapping fails here). Several rows for one person are summed. |
| Differences (listed, not refused) | Someone approved but not in the register. Someone paid with no approved time (a salary or bonus). Hours that differ from the approved time by more than a minute. Cash tips that differ from those entered at clock-out. |
| Draft | An import is kept as a draft until posted. Importing again replaces the draft. Each import is audited as `payroll.import`, with the file's SHA-256. |
| Posting | One journal per company, dated the pay date the owner picks, source `payroll`, audited as `payroll.post`. Per location: debit 6000 Wages (gross less tips), 2310 Tips payable (paycheck tips), 2010 Employee reimbursements payable and 6010 Payroll taxes (employer); credit 1050 Cash drawers (the cash part) and 2300 Payroll liabilities (the rest: withholdings, deductions, employer taxes and the net pay the provider draws from the bank). The provider's bank withdrawal later clears 2300 through the bank inbox. |
| Locations | Each person's amounts are split across the places they worked in the period, by approved time, with overtime counting one and a half and carried-forward lines included. Rounding is to the cent, with largest remainders first. Pay with no time behind it goes to the location of the person's job. Each location's lines balance on their own. |
| Approval | The owner posting is the approval (like an owner-approved credit, #86), so the journal posts at once without a second approver. Closed months refuse it like any post. |
| Corrections | Importing a corrected register for a posted period makes a new draft that says it corrects the posted one. Posting it reverses the old journal on the new pay date and posts the new one, in one step. Both journals stay linked in the books. |

The cash part is taken from the location's cash account; receipts for it are #278 below. There's no "gross versus approved" money check either, because Business OS doesn't hold pay rates. Hours and tips are compared instead.

## Pay stubs (#262)

| Topic | How it works |
|---|---|
| Source | Each posted register import (#261) gives everyone in it a stub. Drafts don't. When a corrected register is posted, the stub shows the corrected figures and a "Corrected" badge. |
| Lines | Gross pay, cash tips already received, card tips paid in the payroll, taxes withheld, deductions, reimbursements, net pay, and how net was paid: by direct deposit (net less the cash part) and in cash. Optional lines that are zero are left out. |
| Who sees what | Everyone sees their own under "My pay" on their profile (`my_pay_stubs`, any signed-in person; someone not in the directory gets an empty list). The owner and HR managers open anyone's from the team directory (`person_pay_stubs`, `payroll.read`), one company at a time. Opening someone else's stubs is audited as `payroll.stub_view`. |
| Limits | The newest 260 stubs (about ten years of weekly pay). |
| PDF | "Print or save as PDF" opens a plain page with the stub and the browser's print dialog. No file is stored. |
| Tax forms | W-2s and other tax forms stay with the payroll provider; the page says so. |
