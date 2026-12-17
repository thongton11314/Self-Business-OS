<!--
Snapshot of the living design doc, exported 2026-12-13 (doc revision 136).
Live doc: https://claude.ai/artifact/RZhUdcj9AdoHucz92G2pNa
Mockups:  https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd
The three diagrams in the live doc are not included here. The live doc wins if
the two differ; when a decision changes, record it in docs/decisions/ and
refresh this snapshot in the same PR.
-->

# Business OS redesign: architecture and functionality

Dec 11, 2026 · @Thong Ton

## Summary

Business OS is rebuilt from scratch as a Rust application on the Internet Computer (ICP). It runs on ICP's confidential subnet so node operators cannot read the books. Staff sign in with Google, Apple, Microsoft or a passkey. It starts as the system for your own service business: several US locations and more than 100 staff, on a responsive website that works on any phone or computer. English comes first.

Four choices shape the design:

1. **Every location, company and holding has its own books from day one.** One ledger per legal entity, every line tagged with its financial unit, so location and company statements always agree.
2. **One canister per organization.** All business data for an organization lives in its own Rust canister with an SQLite database. A second organization later gets its own canister, fully isolated.
3. **One access model.** A grant says who, which role, which place in the hierarchy, and whether they operate there or only oversee.
4. **Bank data flows in automatically where a feed exists.** US banks connect through SimpleFIN or Plaid; CSV import stays as the fallback.

The idea and scope come from the earlier Business OS, but nothing is carried over from its code.

## Lessons from the earlier version

The uploaded code is v0.3.4 plus the draft Financial Units work: a FastAPI API, a Next.js web app and PostgreSQL 17 run by Docker Compose, with 47 database migrations, 14 API modules and about 58,000 lines of Python and TypeScript.

| Area | How it works today | Problem it causes |
| --- | --- | --- |
| Financial ownership | Company ledger first; Financial Units added in migrations 0031 to 0047 with signed activation manifests, historical custody and archive segments | Most new code is migration and cutover logic, not product features |
| Access control | Scoped RBAC, then company autonomy cutover, then location responsibility, then unit grants | Four overlapping rules; documented over-broad owner access needed a staged fix |
| API code | Logic lives in router files of up to 1,706 lines; about 120 raw SQL `text()` blocks | Hard to test rules without HTTP and a database; modules reach into each other's tables |
| Web app | One `/admin/[section]` page switches between about 50 sections; files up to 1,817 lines; one 1,546 line translation file | Slow to navigate and change; no typed API client; no deep links per company or location |
| Background work | Governance scheduler runs inside the API process | A busy scheduler slows requests; jobs stop when the API restarts |
| Files | Attachment bytes stored in PostgreSQL | Database and backups grow with every receipt and statement |
| Currency | One ledger currency per legal entity | No path to foreign bank accounts or consolidation across currencies |
| Docs | 82 Markdown files at the repo root, many of them phase acceptance reports | Current behavior is hard to find among historical records |

Ideas carried into the new build: immutable posted journals with reversal-only corrections, an append-only audit trail written with each change, invitations with approval, English and Vietnamese, and the strict split between legal entities and operating locations.

## Target architecture

Business OS runs entirely on the Internet Computer: a web app served from an asset canister, one Rust canister per organization holding all of its business data, and a small files canister, all on ICP's confidential subnet.

&#91;embedded content: ICP architecture · 4 canisters on the confidential subnet\]

The browser talks to the canisters directly with the user's signed session. Bank feeds and email go out through HTTPS outcalls.

### Runtime

| Part | Job | Technology |
| --- | --- | --- |
| Web app | Screens, forms, dashboards; responsive for phone, tablet and desktop | React, TypeScript, Vite, TanStack Router and Query, Tailwind, shadcn/ui; served by an ICP asset canister |
| Organization canister | All business rules, authorization and data for one organization | Rust, `ic-cdk`, SQLite on stable memory (`ic-rusqlite`), Candid interface |
| Files canister | Receipts, bank statements, exports, uploaded in 1 MiB chunks | Rust, stable structures |
| Directory canister | Maps each signed-in user to their organization; creates organization canisters | Rust, stable structures |
| Timers | Bank sync, recurring documents, deadlines and reminders | ICP canister timers inside the organization canister |
| Outside services | Bank feeds, point-of-sale sales, email delivery, AI assistant, maps | HTTPS outcalls to SimpleFIN or Plaid, Square (point of sale), an email API, and Anthropic's API for the AI assistant; Google Maps loads in the browser |

TypeScript bindings are generated from each canister's Candid file, so a changed method breaks the web build instead of a user's screen. ICP limits shape three rules: uploads and exports move in chunks under the 2 MiB message cap; reports read precomputed balances so a query stays under 5 billion instructions; long jobs such as a bank sync run in timer steps under the 40 billion instruction cap per update.

Performance rules every feature follows (pre-production review S3 to S5):

- **Verified amounts:** amounts on approval cards and payroll are fetched by an update call when the card opens, about 1 to 2 seconds. That gives a consensus-backed answer for decision 0003 #13 without building a certification tree over SQLite.
- **Balances and rollups:** running balances are keyed by company, location, account and period. Business-line and program totals live in separate sparse rollups, and dashboards read a daily metrics table. Reports read only these, never journals.
- **Lists and replies:** lists page by keyset (the last id seen), never by offset, on composite indexes. Every reply stays under the 2 MiB message cap.
- **Memory:** the SQLite page cache is bounded (64 MiB), far under the 3 GiB production heap, so a large database never traps on memory.

### Modules

Inside the organization canister the code is split into Rust modules: access, organization, ledger, treasury, revenue and expenses, planning, reporting, governance and audit. Each module owns its own SQLite tables and exposes a small Rust interface to the others; no module writes another module's tables. Business rules live in plain Rust with no ICP code, so they are unit-tested on a laptop in milliseconds.

Every change and its audit record commit together in one canister call, which ICP runs atomically. Posting a journal also updates the running balance table (account, unit, period), which is what makes statements fast.

### Organization and ownership model

The hierarchy has two separate trees that meet at the Financial Unit:

- **Legal tree:** Organization (the tenant) contains Legal Entities (companies and holdings). Each legal entity owns a chart of accounts, fiscal calendar, functional currency and one statutory ledger.
- **Operating tree:** Financial Units are the places that run their own money: a holding office, a company head office, or a location. Regions and districts are grouping nodes for oversight and reporting; they never hold money.

Every Financial Unit belongs to exactly one legal entity. Every journal line, bank account, cash drawer, document, budget and report is stamped with both the legal entity and the financial unit. Location books are the legal entity's ledger filtered by unit, so a company's statutory statements and each location's statements always agree.

&#91;embedded content: Ownership model · legal tree and operating units\]

Company A's statements are the sum of its three units; Region North can read and review Locations 1 and 2 but cannot post in them.

### Access model

Access is one table of grants: user, role, hierarchy node, mode. A role is a named set of capabilities such as `ledger.post` or `bank.reconcile`. Mode is either **operate** (do the work, exact node only) or **oversee** (read, review, request corrections across the node and everything under it). Granting oversee on a region never lets someone post a journal in one of its locations.

The organization canister checks the caller's grant on every call before touching data. Isolation between organizations comes from separate canisters: one organization's code path can never read another's database.

### Sign-in

Users sign in with Google, Apple, Microsoft or a passkey; nobody has to create or understand an ICP identity.

| Method | How it works | Release |
| --- | --- | --- |
| Continue with Google, Apple or Microsoft | The app opens Internet Identity 2.0 (id.ai), which shows those buttons; the user picks one and returns signed in | 1 |
| Create account with a passkey | For staff without those accounts: Face ID, fingerprint or device PIN, no password | 1 |
| Email and password | Accounts kept by the Business OS canister: Argon2 password hashes, email verification through an email API, the canister issues the session | Later, only if needed |

- **Linking a person to their company:** an admin invites someone by email or QR code. The invite holds a one-time code; the first sign-in redeems it and binds that login to the employee profile and its grants. The app never relies on the sign-in provider sharing an email address.
- **Session:** Internet Identity gives the browser a signed, time-limited delegation (8 hours by default). Every canister call carries it, and the canister checks the caller against its grants.
- **Session length is enforced in the browser:** the sign-in expiry is set when the browser asks Internet Identity for the delegation. The canister sees only the caller, not when that sign-in expires, so decision 0003 #8 is a browser-side limit, and a stolen session lasts up to its length. Short lengths for Admin, HR and Owner (1 hour by default) keep that window small (review S14).
- **Staff on shared devices:** a location manager can issue a short-lived passkey enrollment code instead of a username and password.

[Why Internet Identity 2.0](https://identitysupport.dfinity.org/hc/articles/39593373981588)

### Bank connections

No open-source service can reach banks directly; every feed goes through a licensed provider. Business OS supports two, chosen per bank account, with CSV import as the fallback for any bank.

| Provider | Banks | Cost | How it reaches Business OS |
| --- | --- | --- | --- |
| [SimpleFIN Bridge](https://beta-bridge.simplefin.org/) | US banks; open protocol | $15 a year, up to 25 banks | You connect banks on SimpleFIN's site and paste one setup token; a timer pulls new transactions every few hours |
| [Plaid](https://plaid.com/pricing) | US and Canada | Free trial up to 10 connected banks; then pay as you go, rate per product from Plaid | Plaid's sign-in window opens in the app; the canister swaps the token and syncs on a timer |
| CSV, OFX or Excel file | Any bank | Free | Upload, map columns once per bank, preview, import |

- **Keys stay inside the canister.** Provider secrets sit in the organization canister's state on the confidential subnet and are never sent to the browser.
- **Same review step for every source.** Imported lines land in one bank inbox, are de-duplicated, matched to ledger entries, and only then reconciled.
- **Read-only.** Feeds only read transactions and balances; Business OS never moves money.

### Core data model

| Record | Owned by | Key fields |
| --- | --- | --- |
| Organization | Platform | tenant id, name, default locale |
| Legal entity | Organization | tax id, functional currency, fiscal calendar, chart template |
| Financial unit | Organization | legal entity, kind (holding, company, location), parent node, status |
| Grant | Access | user, role, node, mode, valid from and to |
| Account | Ledger | legal entity, code, type, reporting mapping |
| Journal and line | Ledger | legal entity, financial unit, period, currency, amount, source reference |
| Bank account | Treasury | legal entity, operating unit (dated history), institution, currency |
| Cash drawer | Treasury | financial unit, custodian, float |
| Document | Revenue and expenses | type, counterparty, financial unit, status, settlement links |
| Plan version | Planning | financial unit, scenario, period lines, frozen flag |
| Report version | Reporting | scope node, period, frozen snapshot |
| Case | Governance | scope node, kind, assignee, due date, evidence links |
| Audit event | Platform | actor, node, action, before and after digest |

### Deployment

**Release pipeline (decided 2026-12-11):**

- **Code review:** Claude reviews every change through a pull request and may merge it to main once GitHub Actions passes.
- **Test copy:** every merge to main deploys to the test copy on ICP automatically. Its hosting spend is capped at $2 a month.
- **Releases:** continuous. A release goes out when a piece of work is done, not on a fixed schedule.
- **Production approval:** only the owner approves each deploy to the live app, every time.
- **Notifications:** build failures and release notes go to the owner by email.

* **Where:** every canister on the public confidential subnet `re2t4`. Canisters that call each other stay on one subnet.
* **How:** GitHub Actions builds and tests each change; a release is deployed with the ICP CLI after your approval. Upgrades keep data in stable memory and check Candid compatibility first.
* **Owners:** two controller identities (yours and a backup kept offline), so a lost device never locks you out.
* **Backups:** canister snapshots before every upgrade, plus a nightly encrypted export you can download.
* **Cost:** storage is about $13.70 per GiB per year and creating a canister about $0.70, paid in cycles bought with your ICP tokens. One organization's books should stay well under 1 GiB in the first years.
* **Web address:** the app gets an `icp0.io` address first; a custom domain can be added later.

## Key design decisions

| Decision | Chosen | Rejected alternative | Why |
| --- | --- | --- | --- |
| Platform | ICP confidential subnet | Regular cloud with PostgreSQL | Your requirement: on-chain hosting with data node operators cannot read |
| Language | Rust for canisters, TypeScript for the web app | Motoko | Mature libraries (SQLite, JSON, crypto), fast tests, strong typing for money |
| Tenancy | One canister per organization | One shared canister for everyone | Hard isolation, independent upgrades, and each organization's storage limit is its own |
| Storage | SQLite inside the canister | Key-value stable structures only | Accounting needs joins, indexes and transactions |
| Location books | One ledger per legal entity, every line tagged with its unit | A separate ledger per location | Company and location statements can never disagree |
| Access | One grant model with operate and oversee modes | Roles plus per-feature flags | One rule to reason about, test and explain |
| Sign-in | Internet Identity 2.0 with Google, Apple, Microsoft or passkey | App-run passwords | No password database to protect; no ICP knowledge needed by staff |
| Reports | Running balances updated at posting | Summing every journal on each request | Keeps report queries under ICP's per-call compute limit |
| Bank data | Feeds by provider plus CSV fallback | CSV only | Less manual work; same review step for every source |
| Web app | React and Vite as static files | Next.js with a server | ICP serves static files; there is no Node server |
| Translation | English in code; Vietnamese added later by a GitHub Action that calls Claude and caches every translated string | Translating at run time | Only new or changed text is translated; no translation cost per visit |

## User flows

Five kinds of people use Business OS, on a phone or a computer, and each sees only the places their grants cover. Staff log hours and expenses daily; managers approve them; the accountant turns them into books weekly and closes monthly; the owner reviews and directs; the CPA reviews and downloads.

&#91;embedded content: Who does what · daily work to month-end\]

| Person | Typical grant | What they do most | Usual device |
| --- | --- | --- | --- |
| Owner | Oversee the whole organization | Review dashboards, approve payroll and large items, send directives | Phone and computer |
| Accountant | Operate one or more companies | Bank review, invoices and bills, journals, month-end close | Computer |
| Location manager | Operate one location | Approve hours and expenses, client work, budgets, hire requests | Phone and computer |
| Staff member | Employee self-service at one location | Clock in and out, expense claims with receipt photos, own profile and pay stubs | Phone |
| CPA | Oversee, read-only, with an end date | Review books, download reports and files | Computer |

### Screens

A scope switcher at the top picks the organization, company or location; every screen below follows it.

| Screen | Contents |
| --- | --- |
| Home | Cash in the bank, revenue and expenses this month, labor cost, budget variance, tasks waiting for you |
| Time and expenses | Clock in and out, timesheets, expense claims with receipt photos, approvals |
| Clients and invoices | Clients, invoices, payments received, aging |
| Vendors and bills | Vendors, bills, payments made, recurring items |
| Bank | Bank inbox, matching, reconciliation, connected feeds |
| People | Team directory, hiring, offboarding, payroll runs |
| Books | Chart of accounts, journals, periods, trial balance |
| Reports | P&L, balance sheet, cash flow, budget versus actual, CPA package |
| Plans | Budgets, forecasts, scenarios |
| Tasks | Approvals, directives, reviews, corrections |
| Settings | Companies, locations, roles, invitations, bank connections, approval limits |

On a phone the menu collapses to a bottom bar shaped by role: owners and managers get Home, Tasks, Ask, Reports and More; staff get Time, Expenses, Ask, Tasks and Me (decision 0016); every screen works at phone width, and the site can be added to the home screen like an app, with no app store.

### First-time setup (owner, about 30 minutes)

1. Open the Business OS web address and choose Continue with Google.
2. Name the organization and add the first company: legal name, tax id, currency, fiscal year start, chart of accounts template.
3. Add locations under the company, and a holding company if you have one.
4. Connect bank accounts: pick SimpleFIN or Plaid for each bank, or choose file upload. Then connect each location's point of sale: Square, or a file import.
5. Enter opening balances per account and location, or import a trial balance file.
6. Invite your accountant and location managers; each invite carries its role and place.

### Joining the team (any staff member)

1. Open the invite link from email, or scan the QR code the manager shows.
2. Sign in with Google, Apple, Microsoft, or create a passkey.
3. Land on Home for your location; the invite is used up and logged.

### Daily work at a location (staff and manager, on a phone)

1. A staff member clocks in from their phone; the location and time are recorded.
2. When they pay for something for work, they snap the receipt and submit an expense claim with category and client.
3. They clock out; the timesheet for the week builds itself.
4. The manager approves hours and expense claims from a phone list, or sends one back with a note.
5. Approved hours feed payroll; approved expenses become bills to reimburse and land in the location's books.

### Bank review (accountant, weekly or daily)

1. Open Bank inbox: feed lines and uploaded files arrive in one list, duplicates removed.
2. Accept suggested matches to deposits, checks and documents in one click each.
3. For unmatched lines, create the expense or revenue right there, with category and location.
4. Reconcile the account to the bank balance for the period.

### Month-end close (accountant, then owner)

1. Work the close checklist per location: drawers closed, bank reconciled, documents approved.
2. Post accruals and adjustments as journals; large ones go to the owner for approval.
3. Close the period; statements are generated and frozen as a version.
4. Owner reviews and signs off; the period locks for that company.

### Owner review (any time)

1. Home shows every company and location side by side: cash, margin, budget variance.
2. Drill into a location to its P&L, then to the journal lines behind any number.
3. Send a directive or a correction request to the manager, with a due date.
4. The manager answers in Tasks with the fix linked; overdue items escalate to you.

## Owner experience

Business OS should answer an owner's three questions in under ten seconds on a phone: how much cash do I have, what needs me, and is any location in trouble. This is part of the design, not decoration: it decides what the canister precomputes, which alerts exist, and what the mockups show first.

### Principles

1. **Plain words first.** Screens say "Money in", "Money out", "Owed to us", "We owe". Accounting terms (accounts receivable, accrual, journal) appear only in the accountant's views or behind a toggle.
2. **Answers, not reports.** Every number on Home is a sentence with a comparison: "Revenue $84,200, up 6% on last month."
3. **One tap to decide.** Approvals show who, what, how much and the receipt on one card, with Approve and Send back buttons. No form to open.
4. **Problems come to you.** The owner never has to go looking; anything unusual becomes an alert or a task.
5. **Phone first.** Every owner action works with one thumb on a phone; the computer adds detail, not extra steps.
6. **Every number drills down.** Tap a figure to see the locations behind it, then the transactions, then the receipt.
7. **Safe by default.** Nothing is deleted; mistakes are reversed with a visible trail, so the owner can explore without fear.

### Owner home screen

| Block, top to bottom | What it shows |
| --- | --- |
| Cash today | Total in all bank accounts, change since last week, cash runway in weeks at the current burn |
| Needs you | Count of approvals waiting, with the oldest first; tap to approve in a swipeable list |
| Alerts | Up to three items in plain words, such as "Location B is 18% over budget on supplies" |
| Locations | One row per location: revenue, labor cost, margin, a green, amber or red health dot |
| This month | Money in versus money out, against budget |
| Coming up | Payroll date and amount, large bills due, invoices overdue |

The health dot uses fixed rules the owner can adjust: amber when margin is 5 points under budget or an invoice is 30 days overdue; red at 10 points under or 60 days overdue.

### Alerts the owner gets

| Alert | Trigger | Where |
| --- | --- | --- |
| Low cash | Projected balance drops below a set floor within 4 weeks | Home, email |
| Over budget | A location or category passes its monthly budget by 10% | Home, weekly digest |
| Unusual spend | An expense more than 3 times that vendor's usual amount | Needs you |
| Overdue client | An invoice 30 days past due | Home, weekly digest |
| Approval waiting | Any approval older than 2 business days | Email reminder |
| Payroll ready | A payroll run is ready for approval | Home, email |
| Security | New Admin or Owner grant, new bank or payroll connection, any change to retention or ownership | Email, immediately |

### Guided setup

A checklist on Home walks a new owner through setup in plain steps, each with a progress mark: add your company, add locations, connect banks, enter what you have in the bank today, invite managers, set approval limits. Each step can be skipped and finished later; nothing is required up front except the company name.

### Weekly digest

Every Monday at 7 AM local time the owner gets one email: cash now and the change on the week, revenue and expenses by location, the top three alerts, approvals waiting, and what is due this week. Every line links straight to the screen behind it. Managers get the same digest for their own location.

### How this shapes the mockups

The first mockups would cover, in order: the owner Home on a phone, the approvals list, a location drill-down, the guided setup checklist, the staff clock-in and expense claim screens, and the weekly digest email. The accountant's computer screens come after the owner and staff screens are approved.

### Later ideas

- **Ask in plain English:** "How much did Location B spend on supplies last quarter?" answered with a number and a link to the transactions, using Claude. Approved for Release 1 as the AI assistant (decision 0015).
- **Month in review:** a one-page summary written in plain language when each month closes, ready to share with a partner or lender.

## People and HR (proposed)

A People module would take each team member, in any US state, from hire to last day in Business OS. Staff, hours, payroll approval and labor cost per location all live in Business OS; a licensed payroll provider calculates taxes, pays staff and files with every state.

### What it holds

| Record | Contents | Who can see it |
| --- | --- | --- |
| Job | Title, company, location, manager, start date, pay type (hourly or salary), schedule | HR, the manager, the person |
| Personal | Legal name, address, emergency contact, date of birth | HR and the person |
| Sensitive | Salary and pay rate, date of birth, home address (SSNs and pay bank details stay in Gusto) | HR and the person only, encrypted with vetKeys |
| Documents | Offer letter, signed policies, certifications (tax forms stay in Gusto) | HR and the person |
| History | Promotions, pay changes, transfers between locations or companies | HR, oversee grants on that place |

**Privacy:** sensitive fields are encrypted in the browser with vetKeys before they reach the canister. Only someone holding the HR capability for that company can decrypt them. A wrong grant elsewhere, a bug, or a support session therefore never exposes an ID number or a salary.

### Onboarding

1. The manager opens a hire request: role, location, start date, pay.
2. The owner or HR approves it, which creates the person's profile and sends the invite.
3. The new hire signs in, fills in personal and tax details, uploads documents and signs policies on screen.
4. A checklist goes to the people involved: equipment, training, drawer custody, uniform.
5. Access turns on at the start date, with exactly the role and place in the hire request.

### Offboarding

1. The manager or HR records the last day and the reason.
2. A checklist runs: hand over keys and company cards, return equipment, final pay, exit notes.
3. All grants end at the close of the last day; sessions are signed out.
4. Records stay for the legal retention period, read-only.

### Payroll

| Option | What you get | Cost | Fit |
| --- | --- | --- | --- |
| Build payroll ourselves | Full control | Months of work, plus registering in every state where staff live, money-transmission licensing and liability for tax errors | Not recommended |
| [Check](https://www.checkhq.com/platform/payroll) or [Gusto Embedded](https://gusto.com/about/bd/gusto-embedded-payroll) API | Payroll screens built inside Business OS; the provider calculates, pays and files in all 50 states and DC | Sales-quoted contract; built for software companies with many customers | Later, if you sell Business OS to other businesses |
| **Gusto Plus, connected to Business OS** | Business OS sends approved hours and pay changes; Gusto runs payroll and multi-state filing; Business OS pulls each payroll back and posts it to the books per location | [$80 a month plus $12 per person](https://gusto.com/pricing) | **Recommended now** |

With the recommended setup, staff and managers work only in Business OS: clock in and out, approve hours, see labor cost against budget. The owner approves each payroll in Business OS, which then appears in Gusto for the final submit. Gusto's Simple plan covers one state only, so Plus is the lowest plan that fits staff spread across states.

If Gusto's API does not allow a step, that step falls back to a file export and import. Moving to an embedded API later keeps the same screens in Business OS; only the connector behind them changes.

## Roles (proposed)

A role is a named set of capabilities. A grant places it on one spot in the hierarchy as **operate** or **oversee**. Business OS ships these roles, and you can copy and edit them or build new ones from a capability checklist.

| Role | Mode | Typical place | Can do | Cannot do |
| --- | --- | --- | --- | --- |
| Owner | Oversee everything; operate the holding | Organization | See all, approve above any limit, approve payroll, sign off periods | Post in a location's books without a separate operate grant |
| Admin | Operate settings | Organization | Companies, locations, people, roles, bank connections | See money or salaries unless also granted |
| Finance controller | Oversee | One or more companies | Review, approve journals and closes, run consolidated reports | Edit settings or people |
| Accountant | Operate | One or more companies | Invoices, bills, journals, bank review, reconciliation, close checklist | Approve their own entries |
| HR manager | Operate | One company | Hire, offboard, profiles, sensitive fields, prepare payroll | Post journals or see bank feeds |
| Location manager | Operate | One location | Approve hours and expenses, client invoices, hire requests, budgets | See other locations |
| Staff member | Self-service | Their own record at one location | Clock in and out, expense claims, own profile, documents and pay stubs | See anyone else's data |
| CPA | Oversee, read-only, with an end date | One or more companies | Read books, reports and audit trail; download the CPA package; share files | Change anything; access ends automatically |

Rules that apply to every role:

- **Four eyes:** whoever creates a journal, variance or payment record cannot approve it.
- **Amount limits:** each role can carry an approval limit per company. Above it, the item goes to the next level.
- **Admins are not bankers** (superseded by [0088](../decisions/0088-global-admin-is-the-top-role.md)): Global Admin is now the top role and holds every Owner permission, money included; money actions still need an authenticator code whenever the Owner role does.
- **Dated access:** every grant can have an end date. Temporary cover for a sick manager expires on its own.
- **Delegation:** a person can only grant capabilities they hold at that place.
- **Quarterly access review:** the owner gets a list of who can do what and confirms or removes each grant.

### Suggested approval limits

Defaults for a multi-location US business; the owner can change any of them per company.

| Item | Approves on their own | Needs the next level above |
| --- | --- | --- |
| Timesheet | Location manager, any amount within scheduled hours | Owner for overtime above 10 hours a week per person |
| Expense claim or vendor bill | Location manager up to $500; accountant up to $2,500 | Controller up to $10,000; owner above |
| Client invoice credit or write-off | Accountant up to $500 | Owner above |
| Manual journal | Accountant up to $5,000 | Controller up to $25,000; owner above |
| Payroll run | None | Owner, every run |
| Hire or pay rate change | HR manager within the approved budget | Owner if over budget |
| New bank connection, period reopen, Admin or Owner grant | None | Owner, every time |

## Experience by person (proposed)

Each person gets a home screen built around their own jobs, so nobody wades through features meant for someone else. The same app adapts to the role at sign-in.

| Person | Home screen opens on | Top jobs | Standout idea | Main device |
| --- | --- | --- | --- | --- |
| Owner | Cash, Needs you, location health | Approve, spot problems, decide where to invest | Every number is a sentence with a comparison, and taps through to the receipt | Phone |
| Admin | Setup health: integrations, hosting, pending invites | Set up companies and people, keep integrations and backups healthy | A single green or red "system health" panel with a fix button on each red item | Computer |
| Location manager | Today: who is clocked in, approvals waiting, this week versus last | Approve hours and expenses, watch location results, onboard staff | Swipe to approve; a weekly scorecard for their location only | Phone |
| Staff member | Clock in button, my expenses, my pay stubs | Clock in and out, claim expenses, see pay | Photo a receipt and the claim fills itself (amount, date, vendor) | Phone |
| HR manager | Joiners and leavers this month, open checklists | Hire, onboard, offboard, keep records | A hire becomes ready to work in one flow: request, approve, invite, checklist, access on day one | Computer |
| Accountant | Bank inbox count, items to match, close checklist | Match bank lines, invoices and bills, close the month | Keyboard shortcuts and bulk match; the close checklist shows what blocks each location | Computer |
| CPA | Closed periods and the CPA package | Review books, download packages, ask questions | Comments on any transaction, answered inside the app instead of by email | Computer |
| Client (external) | Their invoices and payment status | See and download invoices, ask a question | A private link per invoice, no account needed | Phone or computer |
| New hire before day one | Their onboarding checklist | Fill in details, upload documents, sign policies | Everything done from the invite link before the first day | Phone |

### A day with Business OS

- **7:00 AM, owner:** the Monday digest says cash is $412,000, up 3%; Location C is amber because two client invoices are 45 days overdue. One tap opens them.
- **8:30 AM, staff member:** clocks in on the phone at the client site; at lunch, photographs a $38 parking receipt and taps Submit.
- **10:00 AM, location manager:** swipes through 14 timesheets and 6 expense claims in two minutes; sends one claim back with a note.
- **11:00 AM, accountant:** 63 bank lines arrived overnight; 58 matched themselves; the other 5 are fixed in the bank inbox in ten minutes.
- **2:00 PM, HR manager:** approves a hire request; the new hire gets the invite and finishes paperwork that evening.
- **Month-end, CPA:** opens the closed period, leaves two questions as comments, downloads the package.

### Best-of-the-best UX ideas

1. **Role-shaped home screens** (above), so each person sees only their jobs. Release 1.
2. **Swipe-to-approve** on phones with the receipt on the card. Release 1.
3. **Receipt photo fills the claim** using text recognition. Release 1, through the AI assistant (decision 0015).
4. **Bank lines match themselves** with learned rules ("Always file Comcast as Internet, Location B"). Release 1 for rules you set; Release 2 for suggested rules.
5. **Comments on anything** (a transaction, invoice, report line), with @mentions, so questions stay with the number. Release 1.
6. **Undo instead of delete:** every change can be reversed and shows its history, so nobody is afraid to click. Release 1.
7. **Search everything** from one box: a client, an amount, a receipt, a person. Release 1.
8. **Plain-language empty states and tips** that explain each screen the first time. Release 1.

## Insights for the owner (proposed)

Insights answer the questions an owner of a multi-location services business asks every month. Each one is a card on Home or in Reports, with a plain sentence on top and a chart below.

| Question it answers | Insight | Needs | Release |
| --- | --- | --- | --- |
| Which locations make money? | Profit and margin by location, ranked, with trend | Books | 1 |
| Will we have enough cash? | Cash for the next 13 weeks from invoices due, bills due, payroll and loan payments | Invoices, bills | 1 |
| Who pays us slowly? | Days to get paid by client, and overdue amounts | Invoices | 1 |
| Do customers come back? | Repeat rate and new versus returning customers (replaces client concentration, decision 0014) | Point-of-sale sales | 1 |
| Where is money going? | Spend by category and vendor, versus last month and last year | Bills, bank | 1 |
| Is anything odd? | Unusual spend, duplicate bills, sudden revenue drops | Bills, bank | 1 |
| Which clients and services are profitable? | Revenue minus labor and direct costs per client and service | Time on clients, payroll | 2 |
| Are staff busy enough? | Utilization: billable hours versus available hours, by person and location | Time on clients | 2 |
| What does labor cost us? | Labor as a share of revenue by location; revenue per employee | Payroll | 2 |
| Are we on plan? | Budget versus actual and a 13-week cash forecast | Plans | 2 |
| What if we open a location, hire two people or borrow to start a business line? | Scenario that shows the effect on cash and profit, including loan repayments and interest | Plans | 2 (see decision 0013) |
| Anything else | Ask your business in plain English | AI service | 1 (AI assistant, decision 0015) |

**Privacy note on AI features:** receipt reading and plain-English questions would send data to an outside AI service such as Claude, outside the confidential subnet. Decision 0015 settled this: the assistant is on for every role in Release 1, the admin can turn it off for the business or one role, and names, contact details and other personal details are removed before a request leaves Business OS.

**Recommended for Release 1:** profit by location, 13-week cash outlook, days to get paid, repeat customers, spend trends and odd-spend alerts. All six come from data Release 1 already collects, so they cost no extra setup.

### Decisions from the experience review

| Topic | Decision | Why |
| --- | --- | --- |
| Client billing | Each client, and each project under it, picks hourly, fixed project, monthly retainer, or a mix; changeable at any time | Your billing is mixed, so the method lives on the client, not in the system |
| Time logging | Clock in and out by default. When clocked in, staff can tag time to a client or project with one tap. The admin can make tagging required per location, role or client, and it is always required for clients billed hourly | Tagging only where it pays keeps staff fast, while hourly invoices and profit by client still get the data they need |
| Invoice delivery | Set per client: emailed PDF, private link, or both | Some clients want a file for their books, others a link to view and download |
| Dashboards | Admins build dashboards from a widget library and assign them to roles; people can add or hide widgets on their own copy | Which metrics matter depends on the business, so the admin decides, not the code |
| Visual style | Chart-first everywhere: every summary is a chart with one plain sentence on top | You prefer graphs, and a chart shows trend and comparison at a glance |

## Dashboards and charts (proposed)

Dashboards are made of widgets. An admin picks widgets from a library, arranges them, and assigns the dashboard to roles; each widget shows only what the viewer's grants allow, so one Owner dashboard shown to a location manager automatically narrows to their location.

### How a dashboard works

- **Templates to start:** Owner, Location manager, Accountant and HR dashboards come ready-made; the admin edits or copies them.
- **Layout:** drag and resize widgets on a computer; on a phone widgets stack in the same order, one per row, and swipe sideways inside a widget for more.
- **Filters on every dashboard:** period, company, location, client; each widget can lock its own period (for example, always "this month").
- **Every chart drills down:** tap a bar to see the locations or clients behind it, then the transactions, then the receipt.
- **One sentence on top:** each widget leads with its finding, such as "Location B margin fell 4 points in November".
- **Export:** any widget downloads as PNG or CSV; a whole dashboard downloads as PDF for the CPA or a partner.
- **Personal copy:** people can hide or add widgets on their own view if the admin allows it; the admin's version stays the default.

### Widget library

| Widget | Chart | Shows | Release |
| --- | --- | --- | --- |
| Cash today | Big number with a 90-day sparkline | Bank balances across all accounts | 1 |
| Cash outlook | Line with a shaded band | Expected cash for the next 13 weeks from invoices, bills, payroll and loan payments | 1 |
| Revenue and expenses | Grouped bars by month | Money in versus money out, 12 months | 1 |
| Profit by location | Ranked horizontal bars | Margin per location, this period versus last | 1 |
| Location health | Grid of colored tiles | Green, amber or red per location with the reason | 1 |
| Spend by category | Bars, top 10 | Where money goes, versus last period | 1 |
| Top vendors | Ranked bars | Spend per vendor | 1 |
| Days to get paid | Bars by client | Average days from invoice to payment | 1 |
| Overdue invoices | Stacked bar by age band | 0 to 30, 31 to 60, over 60 days | 1 |
| New vs returning customers | Stacked bars by month | Returning and new customers, with the repeat rate (replaces client concentration, decision 0014) | 1 |
| Approvals waiting | List with counts | Items waiting, oldest first | 1 |
| Hours this week | Bars by location | Clocked hours and overtime | 1 |
| Unusual activity | List | Odd spend, duplicate bills, revenue drops | 1 |
| Headcount | Line | Staff by location over time, joiners and leavers | 1 |
| Profit by client or service | Ranked bars | Revenue minus labor and direct cost | 2 |
| Utilization | Bars by person or location | Billable hours versus available hours | 2 |
| Labor cost share | Line by location | Labor as a share of revenue | 2 |
| Budget versus actual | Bars with a target marker | Spend and revenue against plan | 2 |
| 13-week cash forecast | Line with a range band | Forecast from plans and history | 2 |
| Custom metric | Number, line or bar | Any account or category the admin picks, with a formula | 2 |

### Chart standards

- One chart library across the app (for example Apache ECharts) so every chart looks and behaves the same.
- A color-blind-safe palette that works in light and dark mode; red, amber and green only for status, never decoration.
- Charts readable at phone width: no more than about 12 bars or 4 lines before grouping into "Other".
- Every chart has a table view and text alternative for screen readers.

### What this adds to the architecture

Widgets read from a daily metrics table that canister timers refresh after each posting batch, on top of the running balances. That keeps every dashboard load to a few small queries, well inside ICP's per-call limits, even with 100+ staff and years of history.

## Insights and growth tools (approved 2026-12-12)

The owner asked how Business OS shows performance, ROI, history over 1 to 3 years, run-rate simulation, new job titles, new business lines, programs such as promotions, loyal customers, and growth funded by loans. The answers below were approved on 2026-12-12 ([decision 0013](../decisions/0013-owner-insights-and-growth.md)). Home stays simple; everything deeper lives under one **Insights** tab.

### Data model additions

- **Two tags on every transaction line:** business line and program, beside the company and location already there. They fill in automatically: from the client's usual business line, and from any program whose dates and scope match. Staff see no extra field unless the admin turns it on. Running balances and daily metrics roll up by both tags.
- **Catalogs in Admin, Business setup**, archived and never deleted. Admins manage job titles, business lines and programs. Loans and past-year totals are money data, so only the owner and Global Admins add or edit them (0088):

| Catalog | Fields |
| --- | --- |
| Job titles | Name, pay band, hourly or salary, billable, default bill rate, default cost rate, default app role. A title is what someone is called and paid; the app role is what they can do. |
| Business lines | Name, start date, manager, target margin, status (active or planned), and planning settings: growth per year and margin, which start from the last 12 months of actuals and can be overridden |
| Programs | Name, type (promotion, campaign, launch, new location, hiring push, loyalty), dates, budget, scope, owner |
| Loans | Lender, balance, rate (fixed or variable, with dated changes), payment, end date, what it pays for. Repayments split into interest and principal in the books automatically. Business OS never makes payments. Release 1; loan-funded plans in what-if are Release 2. |
| Past years | Monthly P&L totals per location for up to 3 years before go-live, uploaded from a template. Used for charts only, never posted to the books (amends [0004](../decisions/0004-functionality-and-releases.md)'s "no data importer" for summaries only). |

### Insights tab

| Screen | What it shows | Release |
| --- | --- | --- |
| Trends | 1, 2 or 3 years of monthly revenue, profit and margin; the same months a year earlier as a faint line; year-over-year table (revenue, profit, margin, labor share, clients, staff); growth split by location, business line or title; imported months shaded | 1 |
| Run rate and what-if | Run rate (last 3 months × 4), trailing 12 months, profit run rate, cash and loans owed. What-if levers: hire by title, change prices, open a location, run a promotion, lose a client, launch a business line paid for with cash, a loan or a mix (amount, rate, term). Cash and profit for 36 months against the current pace, lowest cash against the floor, interest paid, loan still owed, and the month the line pays for itself. Scenarios are saved and compared, and never change the books. Existing loans and each line's planning settings are always included. | Run-rate figures 1; what-if 2 |
| Programs and ROI | Invested, returned, ROI and payback for each location, business line and program, with a cumulative chart. Promotions show new clients won, discounts given and clients kept after the promotion ends. | Locations and lines 1; programs and promotions 2 |
| Clients and loyalty (replaced by "Customers and sales, B2C" below) | Client since, lifetime revenue, last 12 months, trend, and an at-risk flag (revenue down 25% or payments slower). Clients kept and revenue kept year over year. Retention by joining year. Loyalty tiers (for example Gold and Silver, with automatic invoice discounts) and referral credits, off until the owner turns them on; their cost shows as a program. | Measures 1; retention by year and tiers 2 |

### Changes to existing screens

- Owner home (phone and desktop): an annual run-rate figure; "same month last year" in the Compare menu; a Location or Business line switch on profit.
- Dashboard builder: new widgets for run rate, year over year, profit by business line, client loyalty, ROI by program and what-if.
- Create invoice: business line shown, taken from the client. Promotion discount lines are added automatically (Release 2).
- Cash outlook: the Release 1 widget covers 13 weeks from invoices, bills, payroll and loan payments. The Release 2 forecast adds budgets and history.

## Customers and sales, B2C (approved 2026-12-12)

The owner's customers are mostly people who pay at the time of service ([decision 0014](../decisions/0014-b2c-customers.md)). This replaces the B2B clients-and-invoices design for day-to-day sales; invoices stay for the occasional business customer.

| Area | Design | Release |
| --- | --- | --- |
| Point-of-sale connections | One per location, picked by the admin: Square direct, or a file import (CSV or Excel, saved column mapping) for any other point of sale. Direct connectors for Stripe, Clover or Toast later, only when a location uses one. Read-only: Business OS never takes or moves money. | 1 |
| Sales screen | Sales today by location and business line, visits, new customers, average sale, card fees. Each service on the point-of-sale menu belongs to a business line, so sales are tagged automatically. | 1 |
| Daily posting | After each day closes: sales, tips (paid to staff), refunds and card fees post to the books per location; the expected deposit is matched in the bank inbox and differences become a task for the accountant. | 1 |
| Cash drawers | Square records cash sales. At close a manager counts each drawer blind, then sees over or short; up to $10 posts to cash over and short, more becomes a task for the owner. Paid-outs need a receipt photo. The deposit bag is matched in the bank feed; a bag not deposited within 2 days raises a reminder. | 1 |
| Cash tips | Staff enter cash tips at clock-out; payroll reports them for taxes. Card tips are paid through payroll. | 1 (entry), 2 (payroll) |
| Customer records | Name, phone or email, home location, visit history, consent flags, matched to point-of-sale customers by phone or email. Staff see first name, last initial and visit history; managers and the owner can open full contact details, encrypted with vetKeys, with each view logged. Export or delete on request. | 1 |
| Loyalty measures | Repeat rate (came back within 90 days), visits per customer, average sale, lifetime value, at-risk customers (twice their usual gap overdue, or three cancellations in a row), new versus returning by month. Replaces the client concentration insight. | 1 |
| Rewards | Visit or spend rewards, prepaid packages (unused balances owed in the books), memberships, referral rewards. Staff apply them at checkout; each type is a program in Programs and ROI. Marketing only with recorded consent. Win-back offers to at-risk customers ship here too (decision 0016). | 2 |
| Retention by joining month | Share of customers still coming back after 3, 6 and 12 months. | 2 |
| Cash or split pay | Each person is paid by direct deposit, cash, or a split. Every dollar runs through payroll with taxes withheld; the cash part comes from the location's safe and the person signs on their phone. Only the owner or HR manager changes it, with a 24-hour wait. Setup warns where a state limits cash wages. How Gusto records the cash part is confirmed before Release 2. | 2 |
| Booking | Calendar per location and staff member, public booking link per location, reminders with consent, members and package holders book without paying again. Booked hours feed utilization. Staff shift schedules live on the same calendar, with swaps the manager approves (decision 0016). | 2 |
| Own checkout (option, not approved) | Checkout inside Business OS with an interchange-plus processor's SDK and Tap to Pay on iPhone or Android, plus pay by bank for memberships. Needs its own owner decision (PCI scope, uptime, "never moves money"). Revisit above about $25k a month in card sales. | Later, if approved |

Mockup boards: 16 (customers and loyalty), 18 (sales and cash drawers), 19 (booking), 20 (close the cash drawer), 21 (payroll with cash or split pay), with changes to owner home, digest, location drill-down, guided setup, dashboard builder and invoice.

## AI assistant (approved 2026-12-12)

People can start most work with a question, and every manual path stays ([decision 0015](../decisions/0015-ai-assistant.md)).

| Area | Design | Release |
| --- | --- | --- |
| Ask from anywhere | ⌘K on desktop and an Ask button on phone take plain questions or requests, typed, spoken or with a photo. Suggested questions fit the screen and role. | 1 |
| Answers that lead somewhere | Each answer gives numbers in a sentence, says where they came from ("How I worked this out"), and offers "Open this": the normal screen with filters set, ready to change by hand. | 1 |
| Drafts, never saves | The assistant fills in the same forms a person uses: expense from a receipt photo, invoice and journal entry; schedule changes and what-if scenarios once they ship in Release 2 (decision 0016). Drafts are marked "not saved" until a person presses Save, Submit, Approve or Pay. It never approves, pays, posts or changes roles, settings or integrations. | 1 |
| Same limits as the person | It reaches data only through the person's own grants and the central guard, so staff see their own hours and expenses, managers their location, the owner everything. | 1 |
| Privacy | Runs on Claude through Anthropic's API. Names, contact details, SSNs, bank and card numbers, salary and home address are replaced with placeholders before a request leaves Business OS and restored only in the browser. Text from receipts, documents and bank lines is treated as data, never as instructions. | 1 |
| Controls | Admin turns it on or off for the business or per role; per-user daily limits; a monthly spend cap set by the owner; usage in Admin; every draft logged as prepared by the assistant. | 1 |
| Outside assistants | A connector (MCP) so the owner's own Claude or ChatGPT can read and draft with their Internet Identity sign-in, under the same limits and confirm rules. Off until the admin turns it on. | 2 |

Design rule for every feature: each screen action is also a clear, typed canister method with a plain description, so the assistant and the connector can use it. Mockup boards: 22 (Ask Business OS, desktop) and 23 (Ask on phone).

## Locations map and interactivity (proposed)

The owner sees every location on a live US map, and every chart and pin can be clicked to dig deeper. Prices below were checked on 2026-12-11.

### Locations map

- A Google map (Maps JavaScript API) shows each location as a pin. The pin colour shows health (green, amber or red) based on a metric the admin picks, such as margin against target or overdue invoices. Pin size can show revenue or headcount.
- Click a pin to open a side panel with that location's key numbers, small trend charts, manager, open alerts and an "Open location" link for the full drill-down.
- Pins group into clusters when zoomed out. Filters cover entity, state, region, metric and date range.
- "Locations map" is also a dashboard widget. It follows access grants, so a manager only sees their own locations.

### Adding a location

1. Type the business name or address. Places Autocomplete suggests registered businesses and street addresses.
2. Pick a match. The name, address, phone and time zone fill in, and the admin reviews them before saving.
3. Not listed (a new office, a home-based site, or an unregistered business)? Type the address and Geocoding places the pin, or drop a pin and drag it into place by hand.
4. The admin can move the pin or edit the details at any time.

### Cost

| Google service | Free each month | After that |
| --- | --- | --- |
| Map loads (Dynamic Maps) | 10,000 | $7.00 per 1,000 |
| Autocomplete requests | 10,000 | $2.83 per 1,000 |
| Geocoding | 10,000 | $5.00 per 1,000 |
| Place Details (Essentials) | 10,000 | $5.00 per 1,000 |

Mostly owners and managers open the map, so even with 100+ staff we expect well under the free amounts, which means $0 a month. Google needs a billing account on file even inside the free tier. We set daily quotas in Google Cloud so the bill can never pass a cap, and the admin portal shows usage.

### Privacy and security

- The map runs in the browser. Google sees the addresses of business locations and the viewer's IP address. It never sees financial numbers, because the app draws metrics on top of the map from canister data.
- Staff home addresses are never sent to Google or shown on the map.
- The API key only works from our domain and only for the Maps APIs. The content security policy only allows Google's map hosts.
- Google's terms limit how long its coordinates can be stored, so we keep Google's place ID and refresh the pin on a timer. Pins the admin places by hand are ours to keep.
- Admin setting for the map provider: Google, open map, or off.

### Open map fallback

MapLibre with OpenStreetMap data. Map tiles can be stored as one file in our Files canister, so no third party sees anything. Addresses are found with the free US Census Geocoder (US only) or a manual pin. Business-name search is not available in this mode.

### Interactive by default

- Every chart is clickable: click a bar, slice or point to see the list behind it, then open the record (invoice, bill or receipt).
- A filter bar on every dashboard covers date range, entity, location, client and project. Filters carry through drill-downs, with a breadcrumb to go back.
- Cross-filtering: click a location on the map or a chart, and the whole dashboard filters to it.
- Hover or tap for exact values and the change against last period.
- Act where you look: send a reminder from the overdue chart, or approve from the approvals widget.
- Command palette (Ctrl or Cmd + K) for search and actions, plus keyboard shortcuts for approvals.
- Dashboards refresh on their own when new data lands.
- Compare mode (this period against last, or location against location), saved views and shareable links that respect access.

### Release plan

- **Release 1:** Google locations map, adding a location with autocomplete or a manual pin, the map widget, clickable charts, the filter bar, cross-filtering, tooltips, acting from charts, and the command palette.
- **Release 2:** location-against-location compare, saved views and shared links, the open map fallback, and client job sites on the map.
- **Later:** Optional location check for clock-in at a site, only after a privacy review.

## Mockups and brand (approved 2026-12-12)

The mockups are on the [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) canvas. All data shown is sample data. Decisions from 2026-12-11:

- **Name:** Business OS, with a simple B logo, a teal accent and the Inter typeface. The style is calm and data-dense, inspired by Stripe, but the visual identity is our own.
- **Light and dark mode:** both, with a switch on every screen and in Profile.
- **Screens:** owner home (phone and desktop), approvals, location drill-down, locations map with Add location, staff clock-in and expense, guided setup, Monday digest, dashboard builder, create invoice, CPA view, new-hire onboarding, staff profile, the Insights tab (trends, run rate and what-if, programs and ROI, customers and loyalty), business setup, sales and cash drawers, booking (Release 2), closing the cash drawer, payroll with cash pay (Release 2), and Ask Business OS on desktop and phone (boards 1 to 23).
- **Map colors:** pins are colored by profit margin against target by default, and the admin can change the metric.
- **Staff app:** hours and expenses in Release 1. Pay stubs from Gusto in Release 2.
- **Digest:** the admin sets the schedule and channel. Nothing is hard-coded.
- **Language switch:** English and Tiếng Việt under Profile and on the sign-in page, ready for when Vietnamese ships.
- **Development:** approved. The owner approved the Release 1 mockups on 2026-12-12 (issue #7, decision 0019), so Release 1 feature work can start.

## Functionality list (approved 2026-12-11)

Release 1 is everything needed to run the business day to day on Business OS. Release 2 adds payroll, budgets and deeper oversight. Later items wait until there is a clear need. Approve each module below; the detail under it says exactly what is in each release.

| # | Module | Release 1 in one line | Decision |
| --- | --- | --- | --- |
| 1 | Platform and admin portal | Hosting health, backups, retention, integrations, session settings |  |
| 2 | Sign-in and accounts | Google, Apple, Microsoft or passkey; invites; authenticator codes |  |
| 3 | Organization | Companies, locations, holding, fiscal year, time zones |  |
| 4 | Roles and access | Role catalog, grants, approval limits, access review |  |
| 5 | People and HR | Profiles, hiring, onboarding, offboarding, documents |  |
| 6 | Time and expenses | Clock in and out, client time tagging, timesheets, expense claims with receipt photos |  |
| 7 | Clients and invoices | Clients, invoices by hour, project or retainer, payments received, aging. Superseded for day-to-day sales by "Customers and sales, B2C" ([0014](../decisions/0014-b2c-customers.md)) |  |
| 8 | Vendors and bills | Vendors, bills, reimbursements, payments made, aging |  |
| 9 | Bank | Feeds, file import, bank inbox, matching, reconciliation |  |
| 10 | Books | Chart of accounts, journals, periods, close checklist, trial balance |  |
| 11 | Reports and CPA | P&L, balance sheet, cash flow, by location and combined; CPA package |  |
| 12 | Dashboards, home and alerts | Dashboard builder with chart widgets, one-tap approvals, alerts, Monday digest, locations map, clickable drill-downs |  |
| 13 | Tasks | Approvals and reminders |  |
| 14 | Audit and files | Audit trail, attachments, expiring share links |  |
| 15 | Payroll | Release 2: Gusto connection |  |
| 16 | Plans | Release 2: budgets, budget versus actual, cash forecast |  |
| 17 | AI assistant | Ask from anywhere, open the normal screen with filters set, and draft on the normal forms, for every role (decision 0015) | Approved 2026-12-12 |

### 1. Platform and admin portal

- Release 1: hosting on the confidential subnet; responsive website with add-to-home-screen
- Release 1: guided setup checklist
- Release 1: hosting health (cycles, burn, days left, storage) with alerts at 90 and 30 days
- Release 1: backups, encrypted export download, restore test in staging; read-only freeze switch
- Release 1: retention per record type with the 7-year floor
- Release 1: session length per role (1 to 24 hours for Admin, HR and Owner)
- Release 2: auto top-up of cycles from an ICP balance
- Release 2: Vietnamese interface through the translation Action
- Later: custom domain; more organizations, one canister each

### 2. Sign-in and accounts

- Release 1: Internet Identity 2.0 with Google, Apple, Microsoft or passkey
- Release 1: several passkeys and a recovery phrase per user
- Release 1: invitations by email link or QR code, with optional approval
- Release 1: authenticator-app codes for high-risk actions, required per role by the admin
- Release 1: profile, language, theme, display time zone
- Release 2: bulk invitations from CSV or Excel
- Later: app-run email and password accounts, only if needed

### 3. Organization

- Release 1: companies (legal entities), an optional holding company, locations
- Release 1: fiscal year, accounting basis and time zone per company and location
- Release 1: archive and restore; history kept
- Release 2: regions and districts as grouping levels for oversight
- Release 2: ownership transfer with the 72-hour wait

### 4. Roles and access

- Release 1: the eight built-in roles; operate and oversee grants with optional end dates
- Release 1: approval limits per role and company, enforced by the canister
- Release 1: maker-checker everywhere; delegation only of what you hold
- Release 1: 24-hour delay and owner email on high-risk settings changes
- Release 2: custom roles from a capability checklist; access preview
- Release 2: quarterly access review report

### 5. People and HR

- Release 1: team directory, job record, manager, location, pay type
- Release 1: hire request, approval, onboarding checklist, access on start date
- Release 1: offboarding checklist, access ends at close of last day
- Release 1: documents and signed policies; vetKeys-encrypted salary, date of birth, home address
- Release 2: transfers between locations and companies with history
- Later: performance notes, training records

### 6. Time and expenses

- Release 1: clock in and out on the phone with location and time
- Release 1: weekly timesheets, manager approval, overtime flag
- Release 1: expense claims with receipt photo, category, client and location
- Release 1: approved claims become reimbursement bills
- Release 1: one-tap tagging of time to a client or project; admin can require it per location, role or client
- Release 1: a receipt photo fills in the claim, through the AI assistant (decision 0015)

### 7. Clients and invoices

- Release 1: client list with contacts, terms, and billing method per client or project (hourly, fixed, retainer or mix)
- Release 1: invoices for hourly, project or retainer work, emailed as PDF
- Release 1: payments matched from the bank feed; partial payments; credits
- Release 1: aging and overdue reminders
- Release 1: invoices built from approved time for hourly clients; delivery per client by PDF, private link or both. Release 2: recurring retainer invoices
- Later: online card payments on invoices

### 8. Vendors and bills

- Release 1: vendor list with terms
- Release 1: bills with receipt or PDF, category, location, approval
- Release 1: payments matched from the bank feed; aging
- Release 1: optional petty cash per location
- Release 2: recurring bills
- Later: 1099 contractor reporting

### 9. Bank

- Release 1: bank accounts per company, assigned to a location
- Release 1: feeds through SimpleFIN or Plaid; CSV, OFX and Excel import with saved column mapping
- Release 1: one bank inbox with duplicate detection
- Release 1: suggested and manual matching, plus matching rules you set; create a bill or invoice payment from a bank line
- Release 1: monthly reconciliation with statement attached
- Release 2: transfers between locations and between companies
- Release 2: check register for paper checks

### 10. Books

- Release 1: chart of accounts from a US small-business template, editable
- Release 1: journals with draft, approve, post; reversal-only corrections
- Release 1: every line tagged with its location; running balances
- Release 1: periods with soft and hard close; close checklist per location
- Release 1: opening balances entered at setup or from a spreadsheet
- Release 2: intercompany entries that post in both companies
- Later: multiple currencies

### 11. Reports and CPA

- Release 1: P&L, balance sheet, cash flow, trial balance, general ledger
- Release 1: by location, by company, or combined for the whole organization
- Release 1: drill from any number to transactions and receipts
- Release 1: frozen month-end versions with owner sign-off
- Release 1: CPA read-only role and CPA package as PDF and Excel, downloaded or shared by expiring link; sales tax collected by state and location, from point-of-sale data (decision 0016)
- Release 2: consolidation with intercompany eliminations; custom layouts
- Later: scheduled report emails; month-in-review summary

### 12. Dashboards, home and alerts

- Release 1: dashboard builder with the Release 1 widget library and role templates; role-shaped home screens; interactive locations map (Google, with manual pins); clickable drill-down charts, filter bar and cross-filtering; command palette
- Release 1: one-tap approvals with receipt on the card
- Release 1: alerts for low cash, unusual spend, overdue clients, waiting approvals, security events
- Release 1: Monday digest email for the owner and each manager
- Release 2: over-budget alerts (needs Plans)
- Release 1: ask questions in plain English through the AI assistant (module 17, decision 0015)

### 13. Tasks

- Release 1: one inbox of approvals and reminders per person, with due dates
- Release 2: directives and correction requests from owner to managers, with escalation
- Release 2: periodic reviews and compliance checklists per location

### 14. Audit and files

- Release 1: append-only audit trail of every change and denied action; search and CSV export; comments with @mentions on any record; search everything from one box
- Release 1: attachments on any record; receipt photos shrunk to about 200 KB
- Release 1: expiring, revocable share links with download log
- Later: full organization data export

### 15. Payroll

- Release 2: Gusto Plus connection: send approved hours and pay changes; owner approves each run
- Release 2: each payroll posts to the books by location; labor cost on Home
- Release 2: staff see pay stubs from Business OS
- Later: embedded payroll inside Business OS through Check or Gusto Embedded, if offered to other businesses

### 16. Plans

- Release 2: budgets per location and company by month, with versions and approval
- Release 2: budget versus actual; forecast that rolls actuals forward
- Release 2: cash flow forecast
- Release 2: what-if scenarios, including a new business line paid for with a loan (decision 0013)
- Later: full driver-based budgets (headcount, rates)

### 17. AI assistant

- Release 1: ask from ⌘K on desktop or the Ask button on phone, by typing, voice or a photo
- Release 1: answers with numbers, how they were worked out, and an "Open this" link to the normal screen
- Release 1: drafts on the normal forms (expense from a receipt, invoice, journal); a person always presses Save, Submit, Approve or Pay
- Release 1: same limits as the person's role; admin can turn it off for the business or one role; daily limits and a monthly spend cap
- Release 2: drafts what-if scenarios; a connector (MCP) for the owner's own Claude or ChatGPT

### Not planned

- Moving money: Business OS reads bank data and never pays or transfers.
- Point of sale and cash drawers: superseded by "Customers and sales, B2C" (decision 0014): Square is the point of sale, and cash drawers are Release 1.

## Architecture decisions (approved)

Approved by the owner on Dec 11, 2026. The architecture is locked; a change from here on is recorded as a new row with its own approval. The guiding rule from that review: **anything a business would want to adjust is a setting in the admin portal, not a code change.**

| # | Topic | Decision | Status |
| --- | --- | --- | --- |
| 1 | Legal setup | Each LLC or corporation is its own legal entity with its own books; consolidated reports across all. Admins add, edit and archive entities and locations in the admin portal | Approve |
| 2 | Fiscal year and basis | Set per company in the admin portal; calendar year is the default. Accrual books with a cash-basis view. Changing it after the first closed period needs the owner and starts at a new year | Approve |
| 3 | Time zones | Set per company and per location in the admin portal; each person can also pick their display time zone | Approve |
| 4 | Who controls the app | You control it now, with a backup identity kept offline. Ownership can be handed over later: the current owner starts the transfer, the new owner accepts, and it takes effect after 72 hours so a stolen session cannot take the app | Approve |
| 5 | Hosting costs | Admin portal shows cycles balance, daily burn, days remaining and a top-up guide; alerts at 90 and 30 days. Optional auto top-up from an ICP balance the admin funds | Approve |
| 6 | Backups and recovery | Admin portal shows the last snapshot and backup, lets an admin run one now, download an encrypted export, and test a restore into the staging copy. At most 24 hours lost; restore within 1 day | Approve |
| 7 | Record retention | Admin sets retention per record type in the admin portal. Financial and payroll records have a 7-year floor that cannot be shortened; longer is allowed | Approve |
| 8 | Scale | Grows automatically: storage canisters for files are added on their own as each fills, and the organization canister is watched against ICP limits with an alert well before any limit | Approve |
| 9 | Uptime and maintenance | Upgrades pause the app for under a minute on Sunday nights, announced in the app first | Approve |
| 10 | Environments | Local, staging on ICP with test data, and production; production deploys only after your approval | Approve |
| 11 | Code and pipeline | Repo thongton11314/Self-Business-OS; GitHub Actions tests every change and builds releases | Approve |
| 12 | Outside services | Admin portal Integrations page: a card each for banks (SimpleFIN, Plaid), payroll (Gusto) and email, with guided steps, a Test connection button and status. Keys are entered once and never shown again | Approve |
| 13 | Sensitive staff data | No SSNs collected; SSNs, tax forms and pay bank details stay with Gusto. Salary, date of birth and home address are encrypted with vetKeys and every view is logged | Approve |
| 14 | One organization or many | Built for many organizations, one canister each; running only yours now | Approve |
| 15 | Web address | Free icp0.io address for now; a custom domain can be added later from the admin portal | Approve |
| 16 | Audit trail | Every change and every denied action recorded with who, when and what; visible to you and the CPA; never editable | Approve |

### Admin portal

The decisions above add an admin portal to Settings. Admins manage day-to-day setup; a few safety settings stay with the owner.

| Area | Admin can | Owner only |
| --- | --- | --- |
| Companies and locations | Add, edit, archive; fiscal year and time zone per company and location | Change a fiscal year after the first closed period |
| Hosting health | See cycles balance, burn, days left, storage used per canister; get alerts | Fund auto top-up |
| Backups | See status, run a backup, download an encrypted export, test a restore in staging | Restore production from a backup |
| Retention | Set retention per record type, at or above the legal floor | None; the 7-year floor cannot be lowered |
| Integrations | Connect, test and disconnect banks, payroll and email | None |
| People and roles | Invite, change roles, end access | Grant Admin or Owner |
| Ownership | None | Start or accept an ownership transfer; manage the backup identity |
| Web address | Add a custom domain | None |

## Security by design (approved)

The confidential subnet stops node operators from reading data, but it does not protect against the people and keys that legitimately reach the app. The biggest risks are a stolen controller key, an over-powered admin, and bugs in our own authorization code, so most controls target those.

### What the confidential subnet does and does not cover

| Covered | Not covered, so we add a control |
| --- | --- |
| Node operators reading canister memory | Whoever controls the canisters can install new code that copies data out |
| Node operators changing results of update calls (consensus) | A single replica answers a query call, and its answer is not certified |
| Tampering with stored data | ICP boundary nodes terminate TLS, so request and reply contents are visible there |
|  | Bugs in our code, a compromised browser or phone, and the outside services we call |

### Threats and controls

| # | Threat | Impact | Control (recommended default) |
| --- | --- | --- | --- |
| 1 | Controller key stolen or lost | Attacker replaces the code and takes everything; or you are locked out | Production controllers are your passkey-protected identity plus an encrypted offline backup key. The build pipeline can deploy to staging only. Production upgrades need your signature; later, a multi-approval wallet such as DFINITY's Orbit can require two people |
| 2 | Admin abuses settings | Quiet changes to integrations, retention or roles | Owner-only list (Admin portal table); every settings change emails the owner; high-risk changes (bank feed, payroll connection, role grants above Manager) wait 24 hours and can be cancelled |
| 3 | Insider fraud | Fake expenses, self-approval | Maker cannot be checker, enforced in the canister; amount limits enforced server-side; nobody can grant themselves access; unusual-spend alerts |
| 4 | Authorization bug | One user sees another location's or company's data | Deny by default; one central guard on every method; anonymous callers rejected; automated tests for every role against every method; in-depth automated security review before go-live ([decision 0018](../decisions/0018-automated-security-review.md)) |
| 5 | Integration tokens leak | Attacker reads bank or payroll data | Tokens are write-only: entered once, stored in canister state on the confidential subnet, never returned by any method or log; read-only scopes only; yearly rotation reminder |
| 6 | Bad data from outside services | Wrong balances or duplicate transactions | Every outcall response is size-capped, schema-checked and de-duplicated by provider transaction id; no inbound webhooks in the first release |
| 7 | Unverified query answers | A faulty replica shows a wrong number before an approval | Amounts shown on approval cards and payroll come from certified data or update calls, not plain queries |
| 8 | Data visible at boundary nodes | Sensitive fields seen in transit | Salary, date of birth and home address are encrypted end to end with vetKeys in the browser |
| 9 | Cycle-drain spam | Attacker floods the canister until cycles run out and it freezes | Calls from principals with no grant are rejected in `inspect_message` before they cost anything; per-user rate limits; upload size caps; cycles alerts and a freezing threshold reserve |
| 10 | Stolen phone or session | Someone acts as a staff member | Passkeys need the device's Face ID or PIN; sessions expire after 8 hours (adjustable); ending a person's access takes effect on their very next call, because every call checks current grants |
| 11 | Bad upgrade | Data corruption or a bricked canister | SQLite lives directly in stable memory, so upgrades do not copy data; each release is tested against a copy of production in staging; snapshot before upgrade; one-click rollback to the snapshot |
| 12 | Supply-chain attack | Malicious dependency or CI change | Locked dependency versions; cargo-deny, cargo-audit and npm audit in CI; protected main branch with your review; reproducible builds so the code hash on ICP matches the tagged release |
| 13 | Web app attack | Script injection steals a session | Certified assets from the asset canister; strict Content Security Policy; no analytics or ad scripts; the Plaid script loads only on the bank connection page |
| 14 | Shared file links leak | CPA package forwarded too widely | Links expire (7 days by default), can be revoked, and every download is logged |

### vetKeys key handling

- One key per company for HR fields, derived on demand; the canister releases it only to a caller whose current grant includes HR for that company.
- The key travels encrypted to a one-time browser key and is dropped on sign-out; it is never stored on the device.
- Keys carry a version number, so a key can be rotated and old records re-encrypted if an HR manager leaves on bad terms.

### Incident response

1. **Freeze:** the owner can switch the app to read-only mode from the admin portal or with the controller key. Everyone keeps viewing; nobody can change anything.
2. **Contain:** revoke the affected grants, rotate integration tokens, and check the audit trail for what was touched.
3. **Recover:** restore from the last good snapshot if data was altered.
4. **Notify:** US state breach-notification laws can apply if personal data leaked; check with your lawyer which ones.
5. **Review:** a written post-incident note and a fix before unfreezing.

### Before go-live

- In-depth automated security review of the canister code against DFINITY's canister security guidelines, plus Claude's checks ([decision 0018](../decisions/0018-automated-security-review.md); no outside reviewer).
- A restore drill from backup into an owner-only drill canister, never staging ([decision 0017](../decisions/0017-pre-production-review-answers.md)).
- A walkthrough of the role matrix with you, checking that every role can do only what the Roles table says.

### Security decisions

Approved by the owner on Dec 11, 2026, with two changes: hardware keys are deferred in favor of passkeys, and admin and owner session length is adjustable.

| # | Area | Decision | Status |
| --- | --- | --- | --- |
| 1 | Keys | Your controller identity is your passkey-protected Internet Identity, used through the ICP command line, plus an encrypted backup key stored offline. Hardware security keys can be added later without any redesign | Approve |
| 2 | Keys | Production upgrades need your signature; the build pipeline can only deploy to the test copy | Approve |
| 3 | Keys | You are the only approver for upgrades for now; a second approver (multi-approval wallet) can be added later | Approve |
| 4 | Sign-in | Every user can add several passkeys (phone, laptop, security key) and a recovery phrase from their profile. Optional authenticator-app codes for a second step on high-risk actions such as approving payroll or changing settings; the admin can require it per role | Approve |
| 5 | Access | Deny by default: every action checks the caller's current role and place, and callers with no role are rejected before any work | Approve |
| 6 | Access | Nobody approves their own entries, and nobody can give themselves more access | Approve |
| 7 | Access | Approval limits are enforced by the canister, not just the screen | Approve |
| 8 | Access | Session length is set in the admin portal: staff and managers 8 hours by default; Admin, HR and Owner roles 1 hour by default, adjustable from 1 to 24 hours | Approve |
| 9 | Access | Every settings change emails you; risky ones (bank or payroll connection, Admin grants) wait 24 hours and you can cancel | Approve |
| 10 | Access | Quarterly access review: you get a list of who can do what and confirm or remove each grant | Approve |
| 11 | Data | Collect the minimum: no SSNs or pay bank details; those stay with Gusto | Approve |
| 12 | Data | Salary, date of birth and home address encrypted end to end with vetKeys; every view logged | Approve |
| 13 | Data | Amounts shown on approvals and payroll come only from verified (certified) reads | Approve |
| 14 | Data | Shared CPA links expire after 7 days, can be revoked, and log every download | Approve |
| 15 | Integrations | Integration keys are write-only: entered once, never shown again, never logged; read-only access only | Approve |
| 16 | Integrations | Everything received from banks, Gusto or email is size-limited, checked and de-duplicated before use | Approve |
| 17 | App | Strict browser security policy, no tracking or ad scripts, and outside scripts only where needed (Plaid on the bank page) | Approve |
| 18 | App | Per-user rate limits and upload size caps to stop spam from draining cycles | Approve |
| 19 | Build | Locked dependency versions, automatic vulnerability scans on every change, and your review before anything merges to main | Approve |
| 20 | Build | Reproducible builds, so anyone can check the code running on ICP matches the released code | Approve |
| 21 | Operations | Snapshot before every upgrade, tested first on a copy of production, with one-click rollback | Approve |
| 22 | Operations | Read-only freeze switch for you, plus the five-step incident plan above | Approve |
| 23 | Operations | A restore drill from backup every quarter, results shown in the admin portal | Approve |
| 24 | Go-live | Independent security review of the canister code before staff use it, priced by quote from the reviewer. Superseded on Dec 12, 2026 by [decision 0018](../decisions/0018-automated-security-review.md): an in-depth automated review plus Claude's checks, no outside reviewer | Approve |

The order from here: approve the architecture above, then confirm the functionality list, then review UX and UI mockups, then build.

## Later: functionality and UX questions

These wait until the architecture is approved.

- [ ] Which US banks hold your business accounts?
- [ ] Are most staff hourly, salaried, or 1099 contractors?
- [ ] Do you bill clients by the hour, by project, or by monthly retainer?
- [ ] What goes in the first release, and what moves to the second?
- [ ] Which screens should the first mockups cover?
