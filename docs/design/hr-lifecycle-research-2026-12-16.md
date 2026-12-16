# How leading HR products run the employee lifecycle (research, 2026-12-16)

The owner asked how the best products handle a person's whole time at the business: applying, their information, property they hold, pay, performance, onboarding and offboarding, and how they make it smooth. This note compares Gusto, Rippling, BambooHR, 7shifts, Homebase, Personio and Workday with what Business OS has on `main` today, and ranks what is worth borrowing. Nothing here is decided; each item needs the owner's go-ahead and a mockup before it is built (CLAUDE.md, owner decisions).

Sources are mostly the vendors' own help centers and product pages (listed at the end), so feature claims are as the vendor states them.

## What Business OS already has

| Stage | Built | Where |
|---|---|---|
| Hiring | Hire request by a manager or HR, approved by HR within the title's pay range, by the owner outside it; approval creates the record, an invite that starts at local midnight on the start date, and the onboarding checklist | [hiring-notes.md](hiring-notes.md), #77 |
| Onboarding | A fixed 7-item checklist per person (`ONBOARDING` in `hiring.rs`), ticked by HR, the manager or the new hire; new hires who sign in early see only their onboarding screen | #77 |
| Information | Directory and jobs per company; My profile with picture; pay, date of birth and home address sealed with the company's HR vetKey | #76, #389, vetKeys |
| Moves | Move to another place with a future first day; access moves at midnight; cancel before the day | [0072](../decisions/0072-moving-people-between-places.md) |
| Pay | Pay ranges per title; payroll dashboard lists pay and job changes in the period; time off; estimated gross; file export to Gusto | [payroll-notes.md](payroll-notes.md) |
| Time and performance | Clock, timesheets, Team hours (today, week, year), reviews with self review, manager review, sign-off and reply | [0069](../decisions/0069-team-hours-and-performance-reviews.md) |
| Offboarding | Last day ends every grant at local midnight after it, cancels invites, opens a fixed 4-item checklist; leftover grants go to the owner as a task | #77, #197 |

What's missing compared with the leaders: a view of everyone being onboarded or offboarded at once, steps that tick themselves, an owner and due date per step, documents to sign, a record of property each person holds, licence expiry, a pay change request with an effective date, and a way to take applications.

## How the leaders do it, by stage

### Applying and hiring

- **Homebase and 7shifts** (hourly, restaurants and shops): post a job once to Indeed, ZipRecruiter and similar boards, collect applications on a phone, then "Add and onboard" turns an applicant into an employee with the onboarding packet in one step.
- **Rippling**: an offer can't go out above the title's pay band without approval; out-of-band offers are blocked or routed to an approver.
- **Personio**: when a candidate becomes an employee in Recruiting, the onboarding template is attached at the same moment.

Pattern: the applicant record becomes the employee record, so nothing is typed twice; pay bands are checked at the offer.

### Information (the profile)

- **BambooHR**: one profile with tabs for personal, job, pay and history; job and pay changes are dated rows, so the history is a timeline. Employees update their own details; changes to sensitive fields go through an approval. Managers press "Request a change" on a profile to start a pay, role or promotion workflow.
- **Rippling** keeps one employee record that drives everything else (apps, devices, payroll, access).

Pattern: one record, one timeline, self-service for the person's own details, approval only where it matters.

### Property (equipment, keys, cards)

- **Rippling** tracks each device assigned to a person. Offboarding asks whether Rippling collects it or the admin arranges the return, then tracks the return order with emails at each step; a scheduled termination holds the return until the last day.
- **BambooHR** has no asset module; customers add a custom "assets" table to the profile.

Pattern: what a person holds is listed on their profile, and offboarding reads that list to build the return steps.

### Pay

- **Rippling**: pay bands enforced at hire and on raises; a raise over a threshold creates a review task for a director; a back-dated change creates a payroll task for an off-cycle run.
- **BambooHR**: "Request a change" with change types (merit raise, band adjustment, promotion), each with its own approvers.
- **Gusto**: a final ("dismissal") payroll, off-cycle, because many states require final pay on the last day or within a few days, some by paper check.

Pattern: pay changes are requests with an effective date and approval by size, not edits.

### Performance

Covered by [0069](../decisions/0069-team-hours-and-performance-reviews.md) (Homebase and Deputy for attendance, Lattice for review cycles). Nothing more to borrow now.

### Onboarding

- **Gusto**: People › Onboarding lists everyone not yet active. Default tasks (invite, I-9, buddy, accounts); tasks required by law can't be removed; overdue tasks are flagged and primary admins are emailed. When every task is done the person moves to Active, or Gusto does it by itself 30 days after the start date.
- **7shifts**: Team › Onboarding tracks each package. The invite shows when it was sent and when it expires (5 days). Documents move to "Needs manager review" (for example I-9 section 2) and then "Completed"; once every document is completed the person is onboarded. A person doesn't appear on the schedule until their invite is accepted.
- **Personio**: steps grouped by who owns them (HR, IT, manager), templates per employment type, deadlines with reminders, weekly reminders for overdue steps, and one view of every active workflow to spot bottlenecks.
- **Workday**: each task lands in the owner's inbox; when a set is done the next set appears. Managers get an "Onboarding setup" task the moment someone is hired.
- **BambooHR**: New Hire Packet (forms and e-signatures) with a progress view per hire and a report of what's signed and outstanding.

Pattern: a pipeline across people, steps with owners and due dates, steps that complete from system events, a "needs review" state, and a clear end.

### Offboarding

- **Rippling**: one termination record, now or scheduled, cascades: apps suspended, passwords off, device return started, all at the time set.
- **Gusto**: final pay as a separate off-cycle payroll; dismissals can't be undone in Gusto.
- **BambooHR, Personio**: the same task lists and templates as onboarding, on an Offboarding tab.

Pattern: the last day is the single trigger; everything else follows from it and is tracked to done.

## Ranked: what to borrow

Ranked by value to a consumer business of about 23 people across several places (0071), against effort.

| # | Pattern | Borrowed from | What it would be in Business OS | Value | Effort |
|---|---|---|---|---|---|
| 1 | **Onboarding and offboarding pipeline** with automatic steps, owners, due dates, Needs review and a clear end | Gusto, 7shifts, Personio, Workday | People › Onboarding: one row per person in flight with progress and the next blocker. Steps such as invite sent (with expiry), invite accepted, details filled, access starts, access ended tick themselves; the rest go to the owner's Tasks with a due date relative to the start or last day; done moves the person to Active | High | Medium. Being mocked up now in the "Show onboarding and offboarding progress" thread |
| 2 | **Property held per person** (keys, company cards, drawer custody, tablets, uniforms) | Rippling, BambooHR custom tables | A Property list on the person's page; onboarding hands items out, offboarding builds "return keys / card / tablet" steps from that list, and a move to another place asks about them | High: replaces a generic "Equipment returned" tick with what they actually hold | Small to medium |
| 3 | **Licences and certifications with expiry** | Salon and restaurant tools; BambooHR custom fields | Licence type, number, state, expiry and a photo per person; reminders 60 and 30 days out; optionally warn when scheduling someone whose licence has lapsed | High for nail salons (state cosmetology licences) and food service | Small |
| 4 | **Documents to sign in onboarding** (offer letter, handbook, policies; tax forms stay in Gusto) | Homebase, 7shifts, BambooHR | Templates per company, signed on the phone before day one, stored in Files, with Needs review for HR; already in the design doc and deferred in #77 | High | Medium |
| 5 | **Pay and job change requests with an effective date** | BambooHR, Rippling | "Request a change" on a person: raise, title, hours; within the title's range HR approves, outside it the owner, like hires; applied at midnight on the effective date and shown to payroll | Medium-high | Medium |
| 6 | **Templates by job title and place** | Personio | Each title or place picks its onboarding and offboarding items, with required items that can't be removed | Medium | Small, once #1 exists |
| 7 | **Profile timeline** | BambooHR | One dated history on the person's page: hired, moves, pay changes, reviews, licences, last day | Medium | Small; the data already exists |
| 8 | **Final pay deadline on offboarding** | Gusto | The "final pay" step shows the state's deadline (for example the last day in California) and is due then | Medium | Small |
| 9 | **Applicants** (job link, apply on phone, stages, turn into a hire request) | Homebase, 7shifts, Workstream | A public apply link per place feeding a simple pipeline; accepting fills the hire request | Medium; useful with high turnover | Large: public form, spam (0057), personal data of non-staff |
| 10 | **Exit reasons and turnover** | BambooHR reports | Reason list on the last day, rehire eligible yes or no, turnover by place on Insights | Low-medium | Small |

## Suggested order

1 now (already in mockups), then 2, 3 and 4 together as an "Onboarding and offboarding v2" mockup set, then 5 and 7, then the rest. Each needs the owner's approval of mockups and a decision record before building.

## Sources

- Gusto: [onboarding checklists](https://support.gusto.com/article/210728175340400/View-and-complete-onboarding-checklists), [add tasks](https://support.gusto.com/team-management/hr-tools/onboarding-checklist/1961356271/Add-tasks-to-your-onboarding-checklists.htm), [self-onboarding status (API)](https://docs.gusto.com/embedded-payroll/docs/employee-self-management), [dismissal payroll](https://support.gusto.com/article/100894844100000/Run-a-dismissal-payroll), [off-cycle payroll](https://gusto.com/product/payroll/off-cycle)
- Rippling: [user provisioning](https://www.rippling.com/user-provisioning), [how Rippling offboards](https://www.rippling.com/blog/how-rippling-runs-it-ensuring-smooth-offboarding), [laptop returns](https://www.rippling.com/use-cases/automate-laptop-returns-prepaid-shipping), [inventory management](https://www.rippling.com/products/it/inventory-management), [raise over threshold task](https://rippling.com/recipes/when-comp-increase-is-over-threshold-assign-review-task), [retroactive pay task](https://rippling.com/recipes/when-comp-change-is-retroactive-assign-payroll-adjustment-task), [compensation bands](https://www.rippling.com/blog/rippling-carta-compensation-bands)
- BambooHR: [onboarding](https://www.bamboohr.com/platform/onboarding), [import tasks for onboarding and offboarding](https://www.bamboohr.com/product-updates/new-import-tasks-modal), [employee records](https://www.bamboohr.com/platform/hr-data-and-reporting/employee-records), [a customer's "Request a change" process](https://handbook.sourcegraph.com/departments/people-talent/people-ops/process/compensation-role-changes)
- 7shifts: [add and invite](https://kb.7shifts.com/hc/en-us/articles/33380749353875-Add-a-new-employee-and-send-their-invite-Getting-Started-for-Managers), [send an onboarding package](https://kb.7shifts.com/hc/en-us/articles/15916165201555-Send-an-Onboarding-Package), [review a package](https://kb.7shifts.com/hc/en-us/articles/34312695809427)
- Homebase: [new hire forms](https://joinhomebase.com/hiring-and-onboarding-old-theme/new-hire-forms/); Workstream: [restaurant onboarding software](https://www.workstream.us/blog/best-onboarding-software-restaurants)
- Personio: [create onboarding and offboarding workflows](https://support.personio.de/hc/en-us/articles/115002529589-Create-onboarding-and-offboarding-workflows), [assign templates](https://support.personio.de/hc/en-us/articles/115002586245-Assign-and-manage-on-and-offboarding-templates)
- Workday (customer guides): [Kean University onboarding guide](https://www.kean.edu/media/njcu-workday-onboarding-guide), [USC new hire reference](https://dornsife.usc.edu/administration-finance/wp-content/uploads/sites/43/2023/11/Reference-guide-to-Workday-onboarding-for-new-hires.pdf)
- Final pay by state: [Paylocity](https://www.paylocity.com/resources/tax-resources/final-paycheck-laws/), [Oyster](https://oysterhr.com/library/final-paycheck-laws-by-state-a-guide-for-us-employers)
