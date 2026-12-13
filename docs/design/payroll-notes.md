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

Left for follow-ups (#259's scope): time off, paid in cash or split pay, the estimated gross on board 25, and per-person pay changes in the "Changes this period" column. The export is #260, the import #261, pay stubs #262.
