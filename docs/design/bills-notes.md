# Vendor bills notes

Vendor bills themselves are described in the design doc, module 8. This file holds the later additions.

## Repeating bills (#299)

Board 29 of the [Release 2 books and money canvas](https://claude.ai/artifact/NE2zstg9QJMqn6p44JhUQa); decision [0036](../decisions/0036-release-2-books-and-money.md).

| Topic | Rule |
|---|---|
| Where | Bills, under the bill list: "Repeat a bill" and the list of repeating bills |
| Setup | Vendor, amount, expense account, location, every week, month, quarter or year, first bill date, ends never, after a number of bills or on a date. Needs the right to enter bills (`ledger.draft`) in the company. At most 200 active or paused per company |
| Entering | The hourly timer enters each bill due today in the organization's time zone, as whoever set the schedule up, and sends it for approval. It is never posted on its own (decision 0016): the usual approval limits and maker check apply, and the amount can be changed before approval. The person who set it up gets a task for each one |
| Dates | A 29th to 31st falls on the last day of shorter months. After downtime only the latest missed date is entered. A date in a closed month is moved to the first day of the next open month and the bill's memo says so |
| Pause, resume, stop | Paused schedules enter nothing; resuming starts at the next date on or after today, with no backfill. Stopped and ended schedules can't restart |
| Paused by the app | An archived vendor or account, or a setter who lost the right to enter bills, pauses the schedule with a reason and a task |
| Data | Tables `bill_repeat` and `bill_repeat_line` (migration 67). No personal data |
| Audit | `bill.repeat_create`, `bill.repeat_pause`, `bill.repeat_resume`, `bill.repeat_stop`, `bill.repeat_enter`, `bill.repeat_end` |
