# Privacy notes (#46)

Pre-production review item S15; decisions [0014](../decisions/0014-b2c-customers.md) (customer privacy), [0015](../decisions/0015-ai-assistant.md) (assistant redaction), [0017](../decisions/0017-pre-production-review-answers.md) (blind index) and [0002](../decisions/0002-architecture.md) #7 (retention). Code: `bos_core::privacy` (the data map and its tests), `bos_core::customers::erase` and `export`, `bos_core::assistant` (redaction). This is a record of what Business OS does, not legal advice.

## Data map

`privacy::DATA_MAP` lists every column that holds personal data. A test fails when a new column whose name looks personal (email, phone, names, address, tax id, birth, salary, SSN) is added without an entry there, so this table can't silently fall behind the schema. Free-text notes are mapped too, because people type names into them.

| What | Where (table.column) | Who sees it in the app | Kept |
|---|---|---|---|
| Customer first name | `customer.first_name` | Staff at their places (first name and last initial). Ask sends a placeholder, never the name | Until the customer asks to be deleted |
| Customer last name, phone, email | `customer.last_name`, `.phone`, `.email` | Managers and the owner; each view of contact details is logged | Until the customer asks to be deleted |
| Customer matching keys | `customer.phone_index`, `.email_index` | No screen. Keyed hashes, useless without the canister's key | Wiped with the contact details |
| Staff names and work contact | `person.display_name`, `.work_email`, `.work_phone` | People with people access where the person works | With the staff records |
| Email confirmations | `email_confirmation.address` (which address a person confirmed, and when; the link's code is kept only as a hash and cleared once used) | The person themselves | With the staff records |
| Profile picture (#389) | `person.picture_file_id` (the image in the files canister, cropped square, about 50 KB) | Whoever can see the person in the directory, and the person; nobody else can open the file, wherever it was uploaded | With the staff records; removing it shows initials |
| Staff legal name, emergency contact | `person.legal_name`, `.emergency_name`, `.emergency_phone` | HR, the owner and the person | With the staff records |
| Pay, date of birth, home address | `person_sensitive.hr_ciphertext`, `.self_ciphertext`, and earlier HR copies in `person_sensitive_history.hr_ciphertext` for 120 days (#276) (sealed in the browser with vetKeys; the canister never holds them in the clear) | HR at the company and the person | With the staff records |
| Payroll hours and provider IDs | `payroll_line` (hours, overtime and cash tips per person and period); `payroll_provider_id.provider_id` and `payroll_register_row.provider_id` (the person's employee ID at the payroll provider); `payroll_time_off` (vacation, sick or holiday hours, with the staff request it came from). No pay rates, tax IDs or bank details | The owner and HR managers at the company; export files only by the owner, each download logged | With the payroll records |
| Time-off requests | `time_off_request` (days, vacation, sick or unpaid, hours per day, the person's note, the approver's reason) (#396). Sick days and notes can be health-adjacent | The person, whoever approves time at their place, HR and the owner | With the staff records |
| Identity link | `identity_link`, `identity_link_history`: the provider (Google, Apple or Microsoft) a sign-in used and that provider's verified email, as Internet Identity signed it, with earlier pairs (#394, decisions 0045 and 0046 Q2). Never used to sign in or to decide access | The person, HR and the owner | With the staff records |
| What each person was paid | `payroll_register_row` (gross, cash and paycheck tips, reimbursements, employee taxes, deductions, employer taxes, net and the cash part, per person and pay run) and the pay stubs built from it; `time_entry.cash_tips_cents`; how each person is paid and the cash part (`pay_method`, `cash_pay_receipt.amount_cents`). Readable in the canister so the books can be posted and stubs shown ([0034](../decisions/0034-pay-figures-readable.md)); pay rates and salaries stay sealed with vetKeys | The person, the owner and HR managers (`payroll.read`); each view of someone else's stubs is logged | With the payroll and tax records |
| Hiring and offboarding | `hire_request.display_name`, `.email`, `.note`; `staff_invite.email`; `offboarding.reason` | HR, the requesting manager and the owner | With the staff records |
| Business contacts | `client.name`, `.email`; `vendor.name`, `.email` | People with invoices or bills access at that company | With the books |
| Company tax id (can be a sole owner's SSN) | `legal_entity.tax_id` | The owner and people allowed to read tax ids | With the books |
| Client job sites (can be a sole client's home) | `client_site.address`, `.lat_e6`, `.lng_e6`, `.next_visit_note` | People who read that company's books, or time at the place | With the books |
| Place addresses | `node.address` | Everyone with access to the place | With the books |
| Email sent by Business OS | `email_outbox.to_addr`; `.body_text`, `.body_html` | No screen | Address with the records; bodies removed once sent or given up |
| Free text | `claim.vendor`, `.note`, `.decision_note`; `time_entry.note`; `timesheet.note`; `bank_line.description`; `invoice_line.description` | Whoever can see the record | With the books |
| Internet Identity principals | `person.principal`, `access_grant.principal`, `audit_event.actor`, `claim.owner_principal`, `file.owner_principal`, `signin_move.from_principal` and `.to_principal` (#376) | Admins and the owner; the audit log for the owner, admins, finance controller and CPA | With the records |
| Receipts and documents | the files canister | Whoever can see the record they belong to | With the books |

The audit trail never stores personal values: changed records are kept as SHA-256 digests, so the log proves what changed without holding the old name or phone number.

## Who processes data for us

| Processor | What it receives | Why |
|---|---|---|
| Internet Computer (DFINITY and node providers) | Everything, stored in the canisters | Hosting |
| Square | Business OS reads sales and the customers attached to them from Square; nothing personal is sent to Square | Point of sale |
| Anthropic (Claude API) | Questions asked in Ask and the tool results, with names, emails, phone numbers, SSNs and account numbers replaced by placeholders first | Ask assistant |
| Resend | The recipient's email address and the email's text | Sending invitations, reminders and digests |
| SimpleFIN Bridge, Plaid | Business OS reads bank transactions; a payee on a transaction can be a person | Bank feeds |
| Google Maps | Place addresses (business addresses, not people's) | Maps and distances |

## Privacy notice (draft for the owner to review)

> **How we handle your information**
>
> We keep your name, phone number and email so we can recognize you at our locations, record your visits and rewards, and, only if you agree, send you reminders or offers. Staff see your first name, last initial and visit history; only managers and the owner can see your phone number and email, and each time they do, it is recorded.
>
> We use a few service providers to run our business: Square for payments at the counter, Resend to send email, Anthropic to answer our own staff's questions about the business (your name and contact details are removed before anything is sent), bank data services to keep our books, and the Internet Computer to host our records. We don't sell your information.
>
> You can ask us at any time for a copy of what we hold about you, or to delete it. When we delete it, your name and contact details are removed everywhere; the record of past sales stays without your name, because tax law requires us to keep our books for at least seven years.
>
> We only text or email you offers if you said yes, and you can say no at any time. If we ever learn that your information was exposed, we'll tell you as the law in your state requires.
>
> Questions: ask at any of our locations or contact [the owner's business email].

The owner fills in the contact line, and may have a lawyer review the text before it goes on a sign, the booking page or receipts.

## Deleting on request

- **Customers:** Customers, a customer, **Delete on request** (managers and the owner, `customers.manage`). It wipes the first and last name (the name becomes "Deleted"), phone, email and both matching keys, turns both consents off, and records when. Visits, sales, package balances and rewards stay, so the books and the owner's reports don't change. The audit entry names the record, not the person. A Square customer id stays linked to the deleted record, so a later sale from the same Square customer doesn't bring the name back. Square keeps its own copy, though: also delete the customer in Square's dashboard, or a new Square customer id for the same person would come in as a new record. A test (`privacy::tests::a_deleted_customer_is_nowhere_and_the_books_still_balance`) adds a customer, checks the scan finds them, deletes them, sends the same Square customer again, then scans every text column of every table for their name, phone and email and checks the books still balance.
- **Open balances:** a customer with an unused package balance or an open invoice can still be deleted: the balance stays owed in the books under the deleted record, and staff can't contact them about it any more. The manager should settle or refund it first if they can.
- **Export:** **Export** gives the customer's details and visits as a file to hand over.
- **Staff:** staff records are kept with payroll and tax records (at least 7 years by default, decision 0002 #7). When a person leaves, offboarding ends their access at once; their records stay for the retention period.
- **Retention holds:** Business OS has no legal hold yet. If the owner is told to keep records for a dispute or audit, don't delete those customers until it's over. A hold switch is a later feature if it's ever needed.

## Consent (texts and emails)

Each customer has two consents, **marketing** and **reminders**, both off by default and shown on the customer's card. Every change is logged in `customer_consent` (#186): kind, given or withdrawn, when, how (staff on the card, the booking page, a STOP reply, the unsubscribe link, or deleted on request) and who recorded it. The log holds the customer id only, never contact details, so it stays after a delete on request. Managers and the owner see the history on the card; staff don't.

Customer messaging (Release 2) must call `customers::may_message` before every send, put the link from `customers::unsubscribe_token` in every marketing email, and pass STOP replies to `customers::stop_reply`. A STOP stops texts to everyone on that phone, because the person replying owns the number. The unsubscribe token is the customer id plus a keyed check, so it can't be guessed or pointed at someone else. The public unsubscribe page and the text-reply hook ship with messaging, since nothing is sent before then.

## Breach steps

Freeze the app (runbook, Freeze the app), find what was exposed using the audit trail and the data map above, then notify affected people as the states they live in require. Most states require notice "without unreasonable delay", some within 30 to 60 days, and some also require telling the state attorney general.
