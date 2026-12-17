# Money coming in: how the design is applied

How Release 1 step 3 (bank accounts and inbox #87, Square #90, point-of-sale file import #91, cash drawers #92, customers #93, feeds #88, matching #89) reads the design doc ("Bank connections", "Bank review", "Customers and sales, B2C", module 9) and decisions 0014, 0017 and 0020. Small choices made while building are listed here so the owner can overturn them.

## Bank accounts and the bank inbox (#87)

| Topic | What the code does |
|---|---|
| Module | `bos_core::bank` owns `bank_account`, `bank_account_unit`, `bank_mapping`, `bank_import`, `bank_import_batch` and `bank_line` (migration 14). It reads the chart (`account`) and places (`node`) to check choices but never writes them. |
| Who | `bank.read`: owner, finance controller, accountant, CPA. `bank.operate` (add accounts, save mappings, import): owner, Global Admin and accountant, at their company. Location managers see nothing. Global Admins hold every owner permission ([0088](../decisions/0088-global-admin-is-the-top-role.md)). |
| Accounts | Belong to one company and post to an active asset (bank) or liability (credit card) account from its chart; the form defaults to 1000 Operating bank account. Only the last 4 digits of the account number are stored. A bank account belongs to a location or office from a date on (dated history); `unit_on` gives the place for any date. Archived accounts keep their lines and take no imports. |
| File import | The browser reads CSV, OFX/QFX or Excel (.xlsx), applies the column mapping saved for that account (date, description, one signed amount column or separate money-out and money-in columns, optional transaction id, date format, sign convention), previews the first lines and lists skipped rows with the reason. OFX needs no mapping (FITID is the bank's id). Excel is read by a small built-in reader (no third-party spreadsheet library in the app). Files over 20 MB are refused. |
| Batches and resume | Lines go in batches of 1,000 (one call each, far under 1 MiB). `start_bank_import` returns the unfinished import of the same file (by SHA-256) with the batches already stored, so sending the same file again sends only what is missing. A batch sent twice stores nothing the second time; a bad line rolls its whole batch back and names the line. |
| Duplicates | A line is stored once per account: by the bank's transaction id when the file has one, else by date, amount, description (spaces and case ignored) and its occurrence in the file, so two identical coffees on one day stay two while the same file imported twice adds nothing. |
| Amounts | Integer cents; positive is money in. Accounting styles are read: `$1,250.50`, `(12.50)`, `12.50-`. |
| Not yet | Matching, rules and reconciliation (#89); feeds (#88). The original file is not kept yet; attaching statements comes with reconciliation and the files canister (#79). A benchmark scenario for imports and the inbox joins with the matching PR, once the dataset has bank lines. |

## Square sales and daily posting (#90)

| Topic | What the code does |
|---|---|
| Module | `bos_core::sales` owns `pos_connection`, `pos_item`, `pos_order`, `pos_entry` and `pos_day` (migration 15); `bos_core::square` builds Square requests and reads replies; `bos_core::localtime` gives a place's local date and hour (US zones). The canister's `pos_sync` runs the timer. Sales reads the chart and places and posts journals through the ledger; it writes nothing else of other modules. |
| Who | `sales.read`: owner, finance controller and accountant at their company, location managers at their location. `sales.connect` (pick a location's point of sale, tag menu items, list Square locations): owner and admins. Staff, HR and the CPA see nothing here (the CPA gets sales through the CPA package, #98). |
| Connection | Each location has one point of sale: Square (with the Square location it reads, from a picker filled by Square's List locations) or a file import (#91). A Square location belongs to one place. The owner pastes a Square access token on the Integrations page: the live card, or the sandbox card for test data (*choice*: the live token wins when both are connected). Square is read-only, so no 24-hour wait. Test connection lists the token's locations. |
| Reading | Every 15 minutes, and right after a location or the token is connected, one replicated Orders search covers up to 10 connected locations (Square's limit per search), completed orders only, oldest change first, 25 per page, up to 8 pages a run. The cursor is Square's page cursor within a search from the newest change seen, kept by `bos_core::sync`, so a page is stored and the cursor moved all or nothing and a read again stores nothing twice. The first read goes back 7 days (*choice*). Nothing is called while no token or no Square location is connected, so an install without Square spends no cycles. A refused token or a Square error shows plainly on the Square card and the Sales screen. |
| Amounts | Each sale becomes ledger-ready amounts per location and day: net sales split across business lines by menu item (remainder cents to the largest line), sales tax, tips, card, cash and other tenders, card fees, and refunds by tender. A later change to a sale (a late refund, a fee added afterwards) adds only the difference, on the day it arrives if its own day was already posted, so posted amounts never change. Menu items take a business line from the item list; untagged sales use the location's default line, else no line. |
| Business day | A sale belongs to the local date of its location when it closed (Square's closed time, US time zones). A day posts after 4 AM local time the next day (*choice*: late closes and tips settle). |
| Posting | One journal per location and day, made by the system with source `pos_sale`, posted at once: Cr 4000 sales (tagged by business line), Cr 2200 sales tax, Cr 2310 tips, Dr 1090 deposits in transit for card, Dr 1050 cash drawers for cash, Dr 2400 for gift cards and other tenders, Dr 5200 / Cr 1090 card fees, Dr 4800 / Cr 1090, 1050 or 2400 refunds. It skips approval: it comes from a read-only source with no human maker, and the control is the expected card deposit (card less fees and card refunds), matched in the bank inbox (#89). A day in a soft- or hard-closed month books on the first day of the next open month with the real day in the memo (#95). A day that can't post (an archived account) is skipped and retried; the others still post. |
| Sales screen | A day's sales, visits, new customers (first visit of a Square customer id), average sale, card fees and the card deposit to expect, by location and by business line, with whether the day has posted (mockup board 18). Admins get a Point of sale tab for connections and menu item tags. |
| Not yet | Cash drawers (#92), deposit matching (#89). |

## Point-of-sale file import (#91)

| Topic | What the code does |
|---|---|
| When | For a place whose point of sale an admin set to File import (any point of sale other than Square). Migration 31 adds the saved mapping to `pos_connection`. |
| Who | `sales.import` (Operate): location managers at their place, accountants at their company, and the owner. Audited per call with counts, never amounts per customer. |
| File | The browser reads CSV or Excel (.xlsx, the same small reader as bank files; 20 MB cap), maps columns once per place (sale or ticket id, date and its format, item, sale before tax; optional tax, tip, paid by, card fee, refund), previews the lines and lists skipped ones with the reason. One line per item; lines with the same sale id are one sale. "Paid by" reads card names as card, "cash" as cash, gift cards, store credit and vouchers as other (prepaid, owed until used), and an empty column as card (*choice*). |
| Calls and duplicates | Whole sales go in calls of up to 1,500 lines (never split across calls). Each sale is stored once by its id at that place (`file:<id>`), and a sale sent again adds only the difference from what was stored, so the same file twice adds nothing and a corrected file fixes amounts; once a day has posted, the difference posts on the day it arrives. A bad line refuses its call and names the line. |
| Dates | The file's date is the place's local date (a sale spanning two dates is refused); dates in the future are refused. Mixed days in one file split into their days. Days post like Square days (after 4 AM the next day). |
| Not yet | Customers from files (no customer id in most exports); a removed sale in a corrected file is not taken back (reverse it in the books). |

## Customer records (#93)

| Topic | What the code does |
|---|---|
| Module | `bos_core::customers` owns `customer`, `customer_link` and `customer_key` (migration 22). It reads `pos_order` (sales) for visits and never writes it. |
| Who | `customers.read`: staff, location managers and the owner see first name, last initial, home location and visits, at the places the customer belongs to (home and every place they visited). `customers.contact`: location managers and the owner open phone and email; each view is audited (`customers.contact_view`), as is each lookup by phone or email (with the search's keyed hash, never the text). `customers.manage`: location managers and the owner add or edit customers, set consent, export and delete on request. Admins, accountants, HR and the CPA see no customers. |
| Protection | Decision 0017 #1: phone and email stay readable inside the canister (confidential subnet) so matching, reminders and export work; vetKeys stays for HR fields. Contact values never go in the audit log. |
| Blind index | HMAC-SHA256 of the normalized phone (digits with country code; US numbers get a leading 1) and email (trimmed, lowercased) under a 32-byte key the canister makes once with `raw_rand`. The key is stored in the canister and never returned by any method. |
| From Square | After each Square read, the timer fetches up to 100 Square customers seen on sales with no record yet (one non-replicated Bulk retrieve call: names and contact details are not money) and matches them: by Square id, then by email when exactly one customer has it, then by phone only when exactly one customer with that phone has the same first name (*choice*: a shared family phone makes a new customer). A match fills in missing contact details and never overwrites what staff typed. Ids Square no longer has are marked so they aren't asked for again. The Square token needs CUSTOMERS_READ. |
| Delete on request | Name and contact wiped (shown as "Deleted"), consent cleared, the Square id stays linked so the person isn't read back in; visits stay as nameless sales so the books don't change (#46). Square still holds its own copy: the owner deletes it there too. |
| Screen | A Customers tab on the Sales screen: search by first name, look up by phone or email, a customer's visits, "Show contact details (logged)", export (a JSON file) and delete with a confirmation, add a customer with consent flags (mockup board 16). *Choice*: staff reach customers there once their menu gets a customers entry with booking (Release 2); the API already serves them the masked view. |
| Loyalty | Measures and at-risk customers on Insights › Customers and loyalty (#94); see [insights-notes.md](insights-notes.md#customers-and-loyalty-94). |
| Not yet | Rewards, win-back offers and messaging in Release 2. |

## Bank feeds: SimpleFIN (#88)

| Topic | What the code does |
|---|---|
| Module | `bos_core::feeds` owns `bank_feed` (which provider account fills which bank account) and `feed_state` (the read window, last run, last error and SimpleFIN's messages), migration 33. `bos_core::simplefin` reads the protocol; the canister's `bank_sync` makes the calls. Lines go into the bank inbox through `bank::insert_line` with the provider's transaction id, so they land once. |
| Connecting | The owner pastes SimpleFIN's one-time setup token on the Integrations page (Bank feeds card). The canister claims it at once with one non-replicated POST (a token works once) and stores only the access address it gets back, which replaces the token on the card. A refused or already used token shows on the card. Bank connections wait 24 hours before any read (0003 #9). |
| Who | `bank.operate`: the owner and accountants link and unlink accounts on the Bank screen, Bank feeds tab, from a picker of the company's SimpleFIN accounts (see Bank feed accounts per company, #195). `bank.read` sees feeds, the last read, errors and SimpleFIN's messages. Every link and unlink is audited. One SimpleFIN account fills one bank account. |
| Reading | Every 8 hours, 17 minutes off the hour, one replicated `GET /accounts` covers every linked account. Bridge asks for 24 requests a day or fewer and disables tokens that go well past it; a replicated call is one request per node (7 on our subnet), so 3 reads a day is 21 requests (*choice*). Linking an account asks for a read soon (not within an hour of the last one). The first read goes back 30 days; each window is 14 days and the next starts 5 days before the last one ended, as Bridge advises, up to 90 days a request. A read is stored in one transaction, so a failed or interrupted read moves nothing and the next run reads the same window again. A reply too large for one call halves the window. |
| Lines | Pending lines are left out (they come back posted). The date is the company's local date of the posted time. Lines in another currency than USD and lines the inbox can't hold (outside the books' dates) are left out without stopping the read. Unlinking stops reads; lines already in the inbox stay. |
| Rules | Lines from a feed go through the same bank rules as imported files (#89). |

## Bank feeds: Plaid (#88)

| Topic | What the code does |
|---|---|
| Module | `bos_core::plaid` owns `plaid_item` (a bank signed in through Plaid Link: its access token, cursor, wait and last error) and `plaid_account` (the accounts it shows, for the picker), migration 42. The canister's `plaid_sync` makes the calls; the feed itself is a `bank_feed` row with provider `plaid`, as with SimpleFIN. |
| Keys | Two cards on Integrations: Plaid (live: Plaid's free Trial, then Production) and Plaid sandbox (test banks). The key is pasted as `client_id:secret` (*choice*: one field, like the other cards). The live key waits 24 hours; the sandbox key is used only while the live card isn't connected, as with Square. Test connection asks Plaid for a link token. |
| Connecting a bank | Owner and admins (`integrations.manage`), on Integrations under the Plaid cards: the canister makes a link token (one non-replicated call), Plaid Link's script opens Plaid's window, and its public token is traded for the access token (one call) and the accounts are read (one call). The token is stored and never returned. A live bank waits 24 hours before it reads and the owner is emailed; a sandbox bank starts at once (*choice*). If the accounts can't be read the bank isn't kept and Plaid is told to drop it. |
| Linking | `bank.operate` on the Bank feeds tab: the picker lists SimpleFIN's accounts and the Plaid accounts of started banks together (Plaid's come from the stored list, no call). Linking a Plaid account makes its bank read its history again by cursor; lines from before 30 days ahead of the link are left out, as with SimpleFIN. |
| Reading | The SimpleFIN timer (every 8 hours) also reads each started Plaid bank that has a linked account and wasn't read in the last hour: replicated `POST /transactions/sync` from the stored cursor, 100 lines a page, up to 3 pages a run (*choice*: every node calls, up to 13 on an application subnet, and Plaid allows 50 calls a minute per bank). More pages waiting runs again in 3 minutes. Each node's reply loses Plaid's request id and live balances before the subnet compares them. A run's pages and the new cursor are stored in one transaction; a failed page stores nothing of that run and keeps the cursor (Plaid asks to restart an update from its first cursor), so an interrupted read resumes without duplicates. |
| Lines | Pending lines are left out (Plaid sends the posted line under its own id). Plaid's sign is flipped (money in is positive here); the date is Plaid's posted date. Lines Plaid changes or removes later stay as they are in the inbox; an accountant can exclude one. Non-USD lines are left out. |
| Errors | A bank's last error shows on Integrations and in the Bank feeds tab's messages; a sign-in that expired (`ITEM_LOGIN_REQUIRED`) says to remove the bank and connect it again (*choice*: Plaid Link's update mode is not built). |
| Removing | Owner and admins remove a bank: Plaid is told (`/item/remove`, so it stops counting toward billing), its feeds stop and lines stay. If Plaid can't be told, the bank is still removed here and the owner's email says to remove it in the Plaid dashboard. |
| Browser | Plaid's script and window are allowed from `cdn.plaid.com` only (`script-src`, `frame-src`), loaded only when someone presses Connect a bank (0003 #17). |
| Costs | Plaid's Trial is free for up to 10 banks; Production bills per bank and month and waits for the owner (0020 #2). Each replicated page costs cycles like a SimpleFIN read. |
## Bank feed accounts per company (#195)

| Topic | What the code does |
|---|---|
| Module | `bos_core::feed_accounts` owns `feed_account` (each SimpleFIN or Plaid account, the company it belongs to, and SimpleFIN's cached list for the picker) and `simplefin_budget` (SimpleFIN requests per UTC day), migration 50. Accounts already linked when the migration ran belong to their bank account's company. |
| Who | The owner and admins (`integrations.manage`) give each feed account to a company on Integrations, Bank feed accounts (audited as `bank.feed.assign`). An account no company has been given shows only there. A company's accountants see only its accounts in the Bank feeds picker, and linking another company's account, or one not given to any company, is refused. An account that fills a bank account can't move to another company until it's unlinked. |
| SimpleFIN budget | Every call to SimpleFIN (claim, picker refresh, Test connection, reads) is counted against 24 requests a UTC day before it goes out: a replicated read counts 7 (one per node), the others 1. A call past the budget isn't made; a read keeps its window and runs again the next day, and the Bank feeds tab shows why. Three reads a day leave 3 single requests for the rest. |
| Picker | The SimpleFIN picker answers from the cached list; it asks SimpleFIN (one request) only when the list is over 12 hours old and the budget allows (*choice*), and a cached list stays usable if that ask fails. Each read also refreshes names and balances. The owner's list on Integrations refreshes the same way, so new SimpleFIN accounts appear there to be given to a company. |
| Hosts | SimpleFIN's claim and access addresses must be on `bridge.simplefin.org` or `beta-bridge.simplefin.org` (the demo token staging uses), with no port or extra `@`, so a crafted token can't send the stored credentials to another host. |
| Re-paste | The claim swaps the setup token for the access address only if the stored key is still that token, so a key pasted again while the claim was out is kept. |

## Bank matching and rules (#89)

| Topic | What the code does |
|---|---|
| Module | `bos_core::matching` owns `bank_match` (each part of a line's match) and `bank_rule`, migration 34. It moves `bank_line.status` from new to matched, categorized (filed) or excluded. Bill and invoice payments go through `bills::record_payment` and `invoices::record_payment`, so the documents and the books agree. |
| Who | `bank.operate` plus `ledger.post` at the company: accountants and the owner. Readers with `bank.read` see how a line was matched. Every match, filing, exclusion, undo and rule change is audited. |
| Second person (#211, decision 0028 #1) | A line from an imported file can't be matched, filed or split by whoever imported that file; someone else with the same rights does it (the owner may file their own imports). The owner can be that second person in every company (#435, [0054](../decisions/0054-owner-works-every-company-bank-inbox.md)): the owner's organization grant gives `bank.operate` in each company, and while a match, category, transfer, undo or rule step runs, its own entries post for the owner; outside those steps the owner still only oversees the books. A rule files lines from imported files only once someone other than its last editor approves it (Approve on the rule; a rule the owner saves counts as approved; any change takes the approval away). Feed lines (SimpleFIN, Plaid) are unchanged. A bank account maps only to an account marked "bank or card" in the chart: 1000, 1010 and 2100 by default, a new account when it's created as one, and others only when the owner marks them. Changing a bank account's books account waits 24 hours, emails the owner and can be cancelled on the Bank accounts tab; the hourly timer puts it into effect. |
| Suggestions | For a new line, exact amounts only, closest date first, up to 5: a location's card deposit for a business day in the 7 days before the line (`pos_day.expected_deposit_cents`), a posted journal that already moved the bank account by the amount within 7 days (a payment recorded on a bill, a journal the accountant entered), a posted bill (money out) or vendor credit (money in) with that balance, and a sent invoice with that balance. |
| Matching | One click on a suggestion, or a split across up to 20 open bills, invoices or credits whose parts add up to the line. A bill or invoice gets a payment on the line's date from the bank account's ledger account. A card deposit posts Dr bank, Cr 1090 deposits in transit at the sales location, and each day matches once. A journal is only linked, once. |
| Filing | A line filed to an account posts the bank side and the account side on its date at the bank account's location (or one picked). The bank account's own ledger account can't be picked. Excluding leaves a line out of the books (a transfer already entered, a line sent twice). |
| Undo | Reverses what a filing or card deposit posted (an opposite journal on the line's date) and puts the line back to review. A bill or invoice payment stays: *choice*, payments are their own record, so reverse the payment's journal in the books first. Journals posted by matching never show as suggestions. |
| Rules | Text the description contains (3 to 80 characters, case ignored), money in, out or either, an account and an optional location, for one bank account or all. New lines are filed as they arrive (after each file batch, and after a rule is saved). The account's own rules come first, then the longest text. A line a rule can't post (a closed month) stays to review. Rules are turned off, never deleted, and count the lines they filed. |
| Reconciliation | `bos_core::reconcile`, migration 35 (`bank_reconciliation`). Per bank account and month, on the Reconcile tab: the books' balance of the account's ledger account at month end and the lines still to review. The accountant (`bank.operate`) prepares it once every line in the month is reviewed and the books equal the statement's ending balance (a difference is shown in dollars), attaching the statement (PDF or photo, through the files module). Someone with `period.signoff` other than the preparer (the finance controller or the owner) signs it off, after a fresh check that nothing changed. From then on the month's lines are locked: no match, filing, undo, exclusion or new line in it (a file with a line there is refused; a feed skips it). |
| Not yet | Suggested rules (Release 2); reopening a signed-off month (the owner reopens the period in the books for now); ticking "bank reconciled" on the close checklist by itself. |

## Transfers between accounts and companies (#296)

| Topic | Rule |
|---|---|
| Finding the other side | A new line on another of your bank accounts with the opposite amount, posted within 5 days. Only accounts the person can file in are offered, closest date first (mockup board 26) |
| Same company | One journal between the two bank accounts (source `bank_transfer`), dated the later of the two lines. Each line is filed against the other bank account |
| Between companies | An intercompany pair (#297): the paying company debits 1400 Due from related companies, the receiving one credits 2450 Due to. Posted on matching, like any bank filing (the bank lines are the evidence); needs bank and posting rights in both companies |
| Undo | Undoing either line reverses the journals and puts both lines back in the inbox (`bank_transfer` ties them, migration 65) |
| One side only | "File as transfer in transit" files the line to 1095 Transfers in transit (counted as cash). When the other side arrives in the same company within 30 days, it is offered first ("filed in transit"); matching files it to 1095 too, so the account clears to zero, and ties the two so undoing either undoes both |
| Imported files | The person who imported a file can't file its lines, transfers included (#211) |

## Check register (#302)

Board 30 of the [Release 2 books and money canvas](https://claude.ai/artifact/NE2zstg9QJMqn6p44JhUQa); decision [0036](../decisions/0036-release-2-books-and-money.md).

| Topic | Rule |
|---|---|
| Where | Bank, Checks tab: one register per bank account, newest number first |
| Recording | Needs bank operate and post rights. A check that pays a bill records the bill payment from the bank account (payee is the vendor); otherwise it posts Dr the chosen account and place, Cr the bank, source `check`. Posting happens at once |
| Numbers | Unique per bank account; a repeat is refused |
| Clearing | The bank line suggests the outstanding check with the same amount (a number in the description ranks first). Matching links the line to the check's journal and posts nothing new; undoing the match makes it outstanding again |
| Voiding | Only outstanding checks. Posts the mirror journal on the void date and, for a bill, removes the payment and reopens the bill. A cleared check can't be voided; a check that paid a claim bill can't either. A voided check is never suggested or matched |
| Stale | Outstanding more than 180 days, in the organization's time zone; shown in amber |
| Data | Table `bank_check` (migration 66). No personal data beyond the payee name already on the bill or journal |
| Audit | `bank.check_recorded`, `bank.check_voided` |

## Suggested bank rules (#303)

Board 30 of the [Release 2 books and money canvas](https://claude.ai/artifact/NE2zstg9QJMqn6p44JhUQa); decision [0036](../decisions/0036-release-2-books-and-money.md).

| Topic | Rule |
|---|---|
| Where | Bank, Rules tab, "Suggested rules" above the rule list. Needs `bank.operate` |
| When | At least 3 lines filed by hand (not by a rule) to the same account and place, in the same direction, within the last 90 days, whose descriptions start with the same words |
| Leading words | Lowercased, up to the first word with a digit (store numbers, dates, references), at most two words, at least 4 letters, and found as typed in the description: "COMCAST CABLE 8774 12/03" gives "comcast cable" |
| Covered | An active rule that already fits every one of those lines hides the suggestion |
| Accept | Saves the rule as if typed (every bank account, that account and place), so it waits for a second person's approval before it files imported lines. Audit `bank.rule_suggested_accepted` |
| Dismiss | Hidden for good (`bank_rule_dismissal`, migration 69). Audit `bank.rule_suggestion_dismissed` |
| Shown | At most 10, newest line first. Worked out on each read; nothing leaves the canister |

## Cash drawers (#92)

Decision 0014 "Cash sales", mockup board 20 (close the cash drawer), Cash drawer tab on the Sales screen.

| Topic | What the code does |
|---|---|
| Module | `bos_core::cash` owns `cash_drawer`, `cash_paid_out`, `cash_close` and `cash_bag`, migration 36. It reads `pos_entry` (cash and cash refunds) and never writes it. A bag's deposit is a `bank_match` row of kind `cash_bag`, written by matching (#89). |
| Who | New capabilities: `cash.operate` (Operate: location managers at their place, the owner) sets up the drawer and float, takes paid-outs and closes the day; `cash.review` (Review: the owner and finance controllers) reviews a close more than $10 off and reopens a close. Accountants are not in the drawer (*choice*). Every change is audited. |
| Drawer | One drawer per location (*choice*; the design has one per location), with a float of $0 to $5,000. Changing the float of a drawer that exists needs `cash.review` and emails the owner (#199), so a manager can't raise the float to hide a shortage. |
| Paid-outs | Cash out for an expense during the day: $0.01 to $1,000 (*choice*), a description, an expense account of the location's company and a receipt photo the person uploaded themselves (required). Refused over the person's expense limit and when the photo already backs another paid-out, petty cash purchase or claim (#199). Posts at once: expense / 1050 Cash drawers at the location. Not once the day is closed. |
| Close | On the day or the morning after (*choice*: a close after midnight). The count is blind: before it the day shows only the float and paid-outs, never cash sales or the expected amount. Expected = float + cash sales − cash refunds − paid-outs, as the point of sale has them at that moment. Up to $10 off (either way) posts 1050 / 6950 Cash over and short at once. More needs a note, posts nothing yet, and each owner (never the closer) gets a task "Cash drawer at … was $15.00 short …: review it". |
| Review | The owner or a finance controller, never the person who counted, accepts it with an optional note; the over or short posts then and the owners' tasks close. |
| Bag | What is over the float is bagged: 1090 Deposits in transit / 1050 at close. In the bank inbox a line of money in for exactly that amount, up to 7 days after close, suggests the bag; matching it posts bank / 1090 at the drawer's location. A bag not matched 2 days after close gives the person who closed it one reminder task (hourly timer, with the approval reminders). |
| Reopen | The owner or a finance controller reopens a close (a miscount): what it posted is reversed, its bag is cancelled and the day can be counted again. Not once the bag is matched; undo that match first. |
| Known limit | The Sales screen still shows a day's cash total to managers, so the drawer screen's blindness is the control, not a secret. Hiding cash from managers on Sales until the drawer is counted would need an owner decision (it changes the approved Sales board). |
| Not yet | Counting by bill and coin (the total is entered); more than one drawer per location; cash tips at clock-out (#81's area). |

## Petty cash (#145)

Design doc module 8 ("optional petty cash per location"), split from vendor bills (#84). On the Expenses screen.

| Topic | What the code does |
|---|---|
| Module | `bos_core::petty_cash` owns `petty_cash_fund` (one per location) and `petty_cash_entry` (purchases, top-ups and counts), migration 44. The money sits in 1060 Petty cash on lines tagged with the location; a fund's balance is the sum of its entries. Journals are posted by the system for the person (source `petty_cash`). |
| Who | Set up, top up and count: `ledger.post` at the location (accountants and the owner). Purchases: `cash.operate` (location managers and the owner) or `ledger.post`. Readers with `ledger.read` see the fund. No new capability (*choice*: reuses the cash drawer and ledger ones). |
| Purchase | $0.01 to $1,000 (*choice*), a description, an expense account of the company and a receipt photo the person uploaded themselves. Refused over the person's expense limit (the same limits as claims and bills, named in the message), when the fund holds less than the amount, and when the receipt photo already backs another expense (#199). Posts debit the expense at the location, credit petty cash. |
| Top-up | From a checking or savings account of the company (not a card, *choice*), $0.01 to $5,000 (*choice*). Posts debit petty cash, credit the bank's ledger account. Records cash someone took out; Business OS moves no money. |
| Count | What was counted; a difference from the balance posts to 6950 Cash over and short (short: debit 6950, credit petty cash; over the reverse). A count that matches posts nothing. Up to $10 off posts at once; more posts nothing yet, shows as waiting for review, and each owner gets a task. Someone with `cash.review` other than the counter accepts it, which posts the difference (#199). Every count is kept and audited. |
| Edge cases | An archived location takes no entries. A closed period refuses the posting through the ledger's own check. One fund per location. |
| Not yet | Archiving a fund. |

