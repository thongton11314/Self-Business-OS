# Business-client invoices (#86)

Invoices are for the occasional business customer ([0014](../decisions/0014-b2c-customers.md)); day-to-day sales come from Square. Code: `bos_core::invoices`, migration 19 `invoices` (tables `client`, `invoice`, `invoice_line`, `invoice_payment`, `invoice_credit`), Candid types in `invoices_api.rs`, screen `frontend/src/invoices/`, client page `/invoice#<code>`.

## Rules

| Rule | How |
|---|---|
| Who | Accountants work invoices (`ledger.draft` for clients and drafts, `ledger.post` to send, record payments, credit and remind). Anyone with `ledger.read` at the company sees them (controller, CPA, owner). |
| Sending | No approval to send ([0016](../decisions/0016-design-review-answers.md)). Sending gives the company's next number, sets the due date from the client's terms and posts Dr 1100 receivables, Cr revenue per line account (4000 unless a line names another revenue account), at the client's location, source `invoice`. |
| Closed months | Invoice, payment and credit entries go through the normal post path, so a soft- or hard-closed month refuses them ([ledger notes](ledger-notes.md#periods-and-close-95)). Pick an open month's date. |
| Payments | Partial payments allowed; more than is owed is refused. Dr the deposit account (1000 unless given), Cr 1100, source `invoice_payment`. Matching a bank line to a payment comes with bank matching (#89). |
| Credits | Up to $500 (`CREDIT_LIMIT_CENTS`) in total on the invoice, counting earlier credits that did not go through the owner, the accountant applies at once (#191); above, it waits for the owner (`invoice.credit_approve`, owner only) and the owner gets an alert. Dr 4800 discounts and credits, Cr 1100, source `invoice_credit`. The owner's approval posts through `ledger::post_approved_journal`, because the owner oversees and has no `ledger.post` in a company. The requester can't approve their own credit. |
| Private link | 32 bytes from `raw_rand` per sent invoice; only the SHA-256 of its hex is stored (`invoice.link_sha256`). The link is returned once to the sender and put in the email. The client opens it with `open_shared_invoice`, an update anyone may make, signed in or not (guard kind `InvoiceLink`), so each open is recorded on the invoice (time only, `invoice_link_view`; the invoice shows the last 20). Someone with `ledger.post` can replace the link (the old code stops at once and the new link shows once) or turn it off; both are audited. A link stops working 90 days after the invoice is paid in full. Drafts, voided, replaced, turned-off, expired and unknown codes all answer "not valid" (#212). The old query `view_shared_invoice` stays only to tell a page loaded before the change to reload. The page shows company, client, lines and totals, with no internal ids or people. |
| Email | Queued in the outbox when the client has an email and isn't "link only": the lines in text and the link to view, print or save as PDF. |
| Reminders | Manual, for sent invoices past due with an email. Records the time sent. |
| Aging | Per client: not yet due, 1 to 30, 31 to 60 and over 60 days late, from unpaid sent invoices. |
| Drafts | Editable and voidable until sent. A sent invoice is never edited; credit it instead. |

## Choices made (reversible)

- "PDF" delivery is the email with the invoice in text and the link, where the client prints or saves the PDF. The outbox has no attachments yet; a real PDF attachment can follow.
- "Link only" clients never get an email even if one is on file.
- No location-manager approval step: the design's roles table lists it, but 0016 says no approval to send, so it was left out.
- Quantities are thousandths and line amounts round half up to the cent, the same in the screen and the canister.

## Hourly invoices from approved time

"From approved time" (`draft_from_time`) starts a draft for an hourly or mix client from `timesheet::approved_entries`: time tagged to the client, in weeks whose timesheet is approved, not yet billed, between two local dates. One line per person, project and rate; the rate is the job title's bill rate, else the client's hourly rate (no rate at all is refused). Hours are thousandths, rounded half up from minutes. The time is marked billed on the draft in the same transaction (`timesheet::mark_billed`), so it can't be invoiced twice; voiding the draft frees it (`unmark_billed`). Editing the draft's lines doesn't free the time.

Payments are deposited to a bank or cash account, never to receivables itself (#204), and a time tag or expense claim takes only a client of its own company.

## Retainer invoices (#301)

Board 29 of the [Release 2 books and money canvas](https://claude.ai/artifact/NE2zstg9QJMqn6p44JhUQa); decision [0036](../decisions/0036-release-2-books-and-money.md).

| Topic | Rule |
|---|---|
| Where | Invoices, Clients: a "Retainer" button on clients billed by retainer or a mix |
| Setup | Monthly amount, the line on the invoice and the day of the month (1 to 31). Needs the right to draft invoices (`ledger.draft`). Only active retainer or mixed clients |
| Preparing | The hourly timer prepares a draft invoice on the day in the organization's time zone, as whoever set the retainer up, with one line at the monthly amount on the company's 4000, and gives them a task to review and send it. Nothing is sent without a person |
| Which month | The month of the next 1st on or after the day it is prepared: on the 1st, that month; on the 25th, the next month. The memo says "Retainer for January 2027". One draft per client and month (`retainer_invoice`), so a retry never makes a second |
| Dates | A 29th to 31st falls on the last day of shorter months. After downtime at most one missed month is prepared |
| Pause, resume | Paused retainers prepare nothing; resuming starts at the next date, no backfill |
| Stops | Archiving the client, changing it to hourly or fixed billing, or the setter losing the right to draft invoices stops the retainer with a reason. Saving the retainer again restarts it |
| Mixed clients | The retainer covers the fixed part; hourly time stays on "from approved time" |
| Data | Tables `client_retainer` and `retainer_invoice` (migration 68). No personal data |
| Audit | `invoice.retainer_set`, `invoice.retainer_pause`, `invoice.retainer_resume`, `invoice.retainer_stop`, `invoice.retainer_created` |

## Client job sites (#330)

Board 40 of the [Release 2 job sites, cycle top-up and Ask what-if canvas](https://claude.ai/artifact/Fy5oXcefvAhA2FKr1V59cU); decision [0039](../decisions/0039-release-2-job-sites-top-up-ask-what-if.md). Code: `core/src/client_sites.rs`, table `client_site` (migration 71).

| Topic | Rule |
|---|---|
| Where | Invoices, Clients: a "Job sites" button on each active client; the Locations map shows them in orange beside our offices and locations, with chips for our locations, client job sites and scheduled this week |
| What | Site name (1 to 80), address (1 to 200), optional next visit date and note (up to 80). At most 50 open sites per client; the same address twice on one client is refused (spacing and case ignored) |
| Who sees | `ledger.read` on the client's company, or `time.read` at the client's office or location (managers already see clients on time entries). Nobody else gets sites from any call, search or Ask |
| Who changes | `ledger.draft` on the client's company, as for the client itself. Audit `client_site.add`, `.edit`, `.pin`, `.archive` |
| Pins | Placed on the map page like a location: the address search (Google maps on), a click on the map, or a typed point. Changing the address clears the pin so it is placed again. No live location is ever stored |
| This week | Next visit within the next 7 days in the organization's time zone, today included |
| Nearest | The closest placed office or location the viewer sees, in metres (shown in miles) |
| Archive | Archived sites, and all sites of archived clients, leave the map, the list and search; the address can be used again |
| Search and Ask | ⌘K search finds a client by a site's name or address. Ask's `job_sites` tool lists sites with the caller's access (no street address to the model) and links to the Locations map (decision 0037) |

