# Hiring, onboarding and offboarding notes (#77)

Design doc "Onboarding" and "Offboarding", mockup board 11, approval matrix row "Hire or pay rate change". Progress view, owners and due dates, held items, licenses, documents and dated pay changes: boards 89 to 96, decision [0075](../decisions/0075-joining-and-leaving-progress.md) (#586 to #592).

## Flow

1. **Request.** A location manager (at their location) or HR (per company) opens a hire request: name, optional email for the invite, place, job title, app role, pay type, pay and start date. A rehire names the person already in the directory.
2. **Approval.** HR approves when the pay is within the job title's range for its pay type; otherwise (above, below, or a title with no range, or no title) the owner approves. Nobody but the owner approves their own request. Turning a request down needs a reason.
3. **On approval**, in one transaction: the directory record (or, for a rehire, a new job on the same record), an invite whose access starts at **local midnight on the start date**, and the onboarding checklist. The invite is issued by whoever may give that role at that place: the approver, or else the requester (a location manager at their location), because HR alone has no `access.grant`.
4. **Early sign-in.** Accepting the invite links the sign-in to the directory record. The grant exists but isn't in force, so the app shows only the onboarding screen: start date, place, the new hire's own items and what the manager is getting ready.
5. **Start date moved** before it arrives: the job, the invite and the accepted grant all move.

## Offboarding

- A manager (at their location) or HR records the **last day** and a reason. Nobody records their own; only the owner ends an owner's or admin's access.
- Every grant of that person ends at **local midnight after the last day** (`valid_to_ns`), so the next call after that is denied. No timer is involved, so nothing can be late. Open invites linked to the person are cancelled and their current jobs end on the last day.
- Whose access ends (#197): the linked sign-in and anyone who redeemed an invite for the person or to their work email, since people who joined by a plain invite are often not linked. Pending grants count too. The recorder ends only grants they could have given (a location manager ends the location's Staff grant, not a company-wide Accountant role); the rest stay, and the owner gets an email and a task to review them. Open invites to the person or their work email are cancelled.
- The offboarding checklist opens: keys and company cards, equipment, final pay to payroll, exit notes.
- Nothing is deleted: the directory record, jobs, audit trail and checklists stay, read-only, for the retention period.

## Data and access

| Piece | Rule |
|---|---|
| `people.staffing` (Manage, new) | Open hire requests and record last days: HR per company, location managers at their location, the owner |
| Approve, turn down, move a start date | `people.manage` at the place (HR, owner); the owner when the pay is outside the range |
| Checklists | Seen with `people.read`; ticked with `people.staffing`, and a new hire ticks their own items |
| Hire roles | Staff, location manager, HR manager, accountant, finance controller. Owner, admin and CPA access are given on purpose, never through a hire |
| Pay | Compared with the title's range when the request is made, then **not stored**: individual pay waits for vetKeys (#78) and payroll. The form says to give it to payroll directly |
| Audit | `hire.request`, `hire.approve`, `hire.reject`, `hire.move_start`, `people.offboard`, `hr_task.done` / `hr_task.undone`, plus the usual `invite.*` and `access.grant` events |

New tables (migration `0041_hiring`): `hire_request`, `offboarding`, `hr_task`; `staff_invite` gains `grant_valid_from_ns` and `person_id`.

## Before the start date

The ingress filter normally drops update calls from callers with no grant in force. A new access kind, `NewHire`, also lets through a caller whose grant hasn't started yet, for `my_onboarding`, `set_hr_task`, `my_profile`, `update_my_profile` and the email confirmation (`my_email_status`, `send_email_confirmation`, `confirm_email`, #592) only. The core still checks every call: a new hire can tick only their own items and change only their own profile.

## Not in this change

Documents and signed policies inside onboarding (the items are ticked; the documents go through Files), pay changes, and re-sending an expired invite (an approved hire's invite lasts seven days, like any invite; HR can send a new one from Invitations).

## Joining and leaving progress (#590)

Board 89 to 91, decision [0075](../decisions/0075-joining-and-leaving-progress.md). Code: `bos_core::joining::progress`, endpoint `joining_leaving` (query), Ask tool `joining_and_leaving`, page People › Joining and leaving (`/people/joining`).

| Piece | Rule |
|---|---|
| Who sees whom | `people.read` at the hire's place, or the place of the leaver's last job: HR per company, location managers at their location, the owner everywhere. Anyone else gets an empty list |
| Which rows | Hire requests and last days in progress, and those finished or turned down in the last 30 days (newest 300 of each looked at) |
| Joining steps | Hire requested, hire approved (HR, or the owner outside the range), invite sent (by email or link), invite opened (late when revoked or within 24 hours of its expiry), let in (a link with no email waits on whoever sent or approved it), email confirmed (the sign-in's confirmed email, 0042), each onboarding item (the new hire's own or the manager's), access starts (local midnight on the start date; late if it passed and nobody signed in) |
| Leaving steps | Last day recorded, open invites cancelled, access ends (local midnight after the last day), roles the recorder couldn't end (waits on the owner; late once access should have ended), each offboarding item |
| States | The first open step waits on someone; once the checklist is reached every open item waits at once. Stuck when any step is late, On track when only dated steps are left, Done when every step is |
| Writes | None. Ticking an item is `set_hr_task`; the rest link to Invitations, Tasks or the access review |

## Owners, due dates and templates (#591)

Boards 90 and 91, decision [0075](../decisions/0075-joining-and-leaving-progress.md). Code: `bos_core::hr_checklist`, endpoints `hr_template`, `save_hr_template`, `review_hr_task`, `skip_hr_task`, `end_access_now`; screens People › Joining and leaving (item menus, End access now) and its Checklist templates view (`/people/joining?view=templates`).

| Piece | Rule |
|---|---|
| Templates | Per company, per job title and kind (joining or leaving). A title with none uses the company's; a company with none uses the built-in lists (the old ones, now with owners and due dates). Up to 30 items, one line of up to 120 characters each. Saving with no items removes the template. Items already made never change. `people.manage` at the company saves; `people.read` reads. Audit `hr_template.save` |
| Owner | `new_hire` (joining only), `location_manager`, `hr_manager` or `owner`. The item waits on everyone holding that role at the person's place or above it; when nobody does, the owners. The person never owns an item about themselves except their own. Items made before #591 have no owner and wait on the manager as before |
| Due date | Days from the start date (joining) or last day (leaving), up to 90 either way; stored as the offset, so moving the start date moves every due date. Late from local midnight after the due day, in the place's zone |
| Late items | The hourly run (`raise_late`, before the reminder email) gives each owner one Tasks reminder pointing at `hr_task:N`, which opens the person on the progress page. The hourly late email now includes these. Ticking, skipping or approving the item finishes the reminders. They are ordinary reminders, so they appear wherever Tasks appears (today's inbox, or Home's Needs you if Tasks folds into it) |
| Review | An item marked "HR reviews" goes to Waiting for review when ticked, with a Tasks reminder for HR at the place. HR or a manager there approves (done) or sends it back; never whoever ticked it, nor the person. Audit `hr_task.submit`, `hr_task.review` |
| Skip | `people.staffing` at the person's place, with a one-line reason up to 300 characters. Shown as Not needed with the reason; Undo reopens it. Audit `hr_task.skip` |
| Joining steps added | Payroll ID added (done when the company has the person's payroll provider ID; not needed when the company uses none), First clock-in (any clock-in from the day before the start; it marks onboarding Done; someone who never clocks in finishes with the rest) |
| Leaving steps added | Shifts after the last day removed (when the last day is recorded; each place's manager gets "Cover N shifts after X's last day", audit `shift.remove_after_last_day`), Last timesheet approved (the week of the last clock-in before access ends: waits on the person until sent, then the manager; late a week after access ends; not needed when they never clocked in), the final pay rule on the item tagged `final_pay` |
| Final pay rule | From the person's work state and how they left (`leave_type` on the last day: resigned or let go). Texas: resigned, by the next regular payday; let go, within 6 days; not said, both shown. Other states: "check your state's rule" until a rule is added |
| End access now | HR or the owner (`people.manage` at the leaver's place), after a last day is recorded, with a reason. Ends now every grant the caller could have given (the owner: all), the rest go to the owner with a task and email as for a last day. The access end moves to now. The owner is emailed when someone else does it. Audit `people.end_access_now` |
| Not yet | The real-business scenario doesn't run a leaver yet |

## Keys, cards and equipment (#586)

Board 93. An item (`held_item`) belongs to a place: a key, company card, equipment, cash drawer, uniform or other, with a value, serial and, for a card only, its last 4 digits (never more; the database refuses anything else). A holding is one person having it, from when it was handed over until it closes as Returned, Not returned (they kept it; a note says what happened) or Written off (the item leaves the place's list; a card or equipment gives the owner a task). One holder at a time.

- **Who:** the place's manager, HR or the owner (`people.staffing` at the place) add items, hand them out and close holdings; `people.read` at the place lists them; the person sees their own on Me and taps "I have it". Audit: `held_item.save`, `holding.give`, `holding.return`, `holding.write_off`.
- **Screens:** People › Keys and equipment (`/people/items`, a place's items and who holds each), the person's page under Team (what they hold and held, Hand out an item), Me (Items you hold).
- **Joining:** a step "Keys and equipment handed over" counts what the hire was given; skipped at a place that keeps no items. Someone who hasn't started yet gets an item on their start date.
- **Leaving:** each item still held when the last day is recorded is its own hand-back row on the leaving page, due on the last day and waiting on the manager, closed from the row's menu. The rows follow the offboarding record, so a changed last day moves them; they turn Late after access ends.
- **Moves:** the move preview lists what the person holds at the old place.

Choices: there's no drawer schedule to read custody from, so a cash drawer is an item like the others; the tab is a section on the person's page (that page has no tabs); write-offs of cards and equipment always go to the owner, as the issue's criterion says, rather than only over a limit.

## Licenses and certifications (#587)

Board 94. A license type belongs to a company and is either a person's (required for chosen job titles, such as a nail technician's TDLR license) or a place's (required at chosen places, such as a salon's establishment license). A license records the issuer, the last 4 digits of its number (never more), an expiry date and an optional file.

- **Who:** HR or the owner (`people.manage` at the company) define types and add a person's license, which counts as checked at once. A person adds their own renewal on Me; it waits for HR to check it, and nobody checks their own. A place's license needs `people.manage` at that place. `people.read` at a place lists its licenses and who is missing one; staff see only their own. Audit: `license_type.save`, `license.save`, `license.check`, `license.remind`.
- **Screens:** People › Licenses (`/people/licenses`: soonest expiry first, who lacks a required license, Add license, the types, a CSV export with last 4 only), Me (Your licenses, Add a renewed license).
- **Reminders:** the hourly timer gives one task and one email at 60, 30 and 7 days before expiry, once each, to the person and their manager; a place's license goes to the owners.
- **Schedule (warn only, the owner's answer):** a shift for someone whose required license is missing, unchecked or expired on that day carries a License flag, and saving it asks "Schedule them anyway?". Confirming sends `confirm_license`; nothing blocks the shift or clock-in.
- **Joining:** a step "Licenses on file" waits on HR while the hire lacks a required license.

Choices: only checked licenses clear the schedule warning; an unchecked renewal still warns until HR checks it. The license number is stored as its last 4 only, so a full number can't leak through exports or the audit trail.

## Flexible license types (#706)

Boards 138 to 140, [decision 0096](../decisions/0096-flexible-license-types.md). Builds on #587 above; existing types keep their behaviour (reminders at 60, 30 and 7 days, held by a person or a place, every requirement needed).

- **Type settings** (`license_type`, migration `202612171805_flexible_license_types.sql`): group, usual issuer (fills a blank issuer), short name, holder (`for_place`, plus `for_business` for the business itself, whose only holder is the company node), runs out or not (a type that never runs out drops the expiry and never reminds), usually good for (months; the add form offers "Renews every 2 years: use <date>"), up to 4 reminder days (1 to 365), a renewal note added to each reminder email, photo (no, optional, required) and whether to ask for an issue date (`license.issued_on`). The holder can't change once licenses are on file.
- **Any one of:** `license_requirement.any_of` groups a title's requirements; holding one license of the group is enough for Missing, the schedule warning and the joining step ("Manicurist or Operator").
- **Something else:** `save_license` takes `new_type` (name, company, business or not) instead of a type id. The type is found by name in any case, or made with `review = 1` and default settings; it counts and reminds at once. Staff may do this for their own license on Me (it still waits for HR's check); only `people.manage` keeps (saving the type clears `review`), edits or merges it. Audit `license_type.new`.
- **Merge** (`merge_license_types`): same company and holder kind; licenses and requirements move, the old type is archived with `merged_into`. Audit `license_type.merge`.
- **Reminders:** only the nearest milestone not yet passed counts, so changing a type's days never sends one for a milestone already behind.
- **Screens:** `/people/licenses` with tabs Licenses (filters by group, type, place and status; Group by type with on file, running out, expired and missing; CSV follows the filters), License types (groups, search, holder filter, archived, Edit, Merge, Archive, Restore, Start from a list) and New to review (Keep, Edit, Fold into). Me's Add a renewed license has Something else.

Choices: the card photo setting is kept but not shown in the editor yet, because the screens have no photo upload for licenses (a type requiring one would refuse every license added in the app); the short name is stored and editable but the schedule warning still names the full type; "Start from a list" offers one list (nail salon in Texas); there is no Ask tool for licenses yet, so the Ask filters in 0096 wait for one.

## The new hire's phone page (#592)

Board 92. Before the start date a new hire signs in and sees only this page (`OnboardingGate` in `frontend/src/people/NewHireHome.tsx`, shown when the caller has no grant in force yet):

- The company and place, "Welcome, Mai", the start date, job title and manager. The manager is the job's manager, else the person who asked for the hire.
- A progress bar over every item, counting "Signed in" and "Confirm your email" too, with how many are left for the hire.
- **For you**, first: Signed in (when the invite was redeemed or let in), Confirm your email (the #369 link: Resend when one is out, an address field when there is none, same 5-a-day limit), then the hire's own items with Mark done (or With HR and Undo for items that need review, Not needed when skipped).
- **The manager is getting ready**: the other items, read-only, as Ready, Not started or Not needed.
- **First day**: when the full app opens (the start date's local midnight), and a footer that pay details never go through this page.

`my_onboarding` now returns the page until the start date's local midnight even when the hire's own items are done (before, it stopped once every item was done and the hire saw "no access" until day one). `my_email_status`, `send_email_confirmation` and `confirm_email` joined the `NewHire` access kind so the hire can confirm their email before day one; every other method still waits for the start.

Choices: the own items use Mark done rather than the board's Start, because the details form and document signing are their own issues (#588 for documents); the manager's items have no In progress state yet, only Ready and Not started. The browser test at 390 px needs a second test sign-in (a new hire) on the local replica, filed as #620.

## Documents signed on the phone (#588)

Board 95. A company keeps documents (`hr_doc`) of three kinds: read and sign (a policy, the handbook), the offer letter, and uploads for HR to review (photo ID, work permit). Each is for chosen job titles, or every title when it names none. Every published version (`hr_doc_version`) is kept as written, with its SHA-256.

- **Who:** HR or the owner (`people.manage` at the company) add documents and publish versions. The person signs their own: a new hire from the invite before day one (`my_hr_docs`, `sign_hr_doc` and `signed_hr_doc_pdf` are in the `NewHire` access kind; nothing else of HR's is). Managers (`people.read` at the person's place) see signed or not, never the text, the copy or the files. Uploads: HR or the owner for the person, or the person once their access has started; only HR or the owner marks one reviewed, never their own. Audit: `doc.save`, `doc.publish`, `doc.sign`, `doc.upload`, `doc.review`, `doc.view`.
- **Signing:** tick "I agree" and type your name. The signature (`hr_doc_signature`) keeps the typed name, the time, the version and the SHA-256 of the exact text signed. The signed copy is a PDF made from that text with the name, time, version and fingerprint at the end, checked against the fingerprint every time it opens.
- **Offer letter:** HR writes it once with `{name}`, `{company}`, `{place}`, `{title}`, `{start_date}`, `{pay_type}` and `{manager}`; each hire sees it filled from their approved hire, and the filled text is what they sign and what is kept. It is only for someone hired through the app.
- **New versions:** publishing gives everyone who signed an earlier version (and whose access has started) the task "Sign the new version of …"; signing finishes it. Older signatures stay. A document changed while a hire is reading is signed as they read it; the newer version then waits as its own row.
- **Screens:** People › Documents (`/people/documents`, HR and owners: the documents, versions, how many signed, a new version), the person's page (signed or not; HR opens the copy, uploads for them and marks reviewed), Me (Your documents), and the new hire's phone page (Documents to sign).
- **Joining:** a step "Documents signed" waits on the person and counts what is left; an upload counts once HR reviews it, and a later version doesn't reopen it.

Choices: the signed copy is rebuilt from the stored text on request rather than stored as a second file, because the text, the version and its fingerprint already fix it exactly; HR uploads for a new hire before day one (the new hire's access before day one stays limited to signing, as the issue says); pay amounts stay out of the offer letter because pay rates are sealed (0034); the owner confirmed this in [0089](../decisions/0089-no-pay-amount-in-offer-letters.md) (#636).

## Pay and job changes with a date (#589)

Board 96 and the approval matrix row "Hire or pay rate change". A change (`job_change`) is a new pay rate, a new title, hourly to salary (or back), or a promotion (title, with or without new pay), on one current job, with the date it takes effect and a reason up to 300 characters.

- **Who asks:** anyone with `people.staffing` at the person's place (managers, HR, the owner). Staff can't, even for themselves. Audit `job_change.request`.
- **Who approves:** HR (`people.manage`) approves pay inside the new title's range and any change without pay; the owner approves pay outside the range, a title with no range, and anything back-dated. Nobody approves their own request except the owner (as in hiring). Sending back needs a note. The asker or an approver can cancel while it waits. Approvers get a task linked to `/people/changes?change=…`. Audit `job_change.decide`, `job_change.cancel`, `job_change.apply`.
- **Privacy:** the new pay is sealed in the asker's browser to the company's HR key (0034); the canister keeps only the cents for the range check and never shows them. A manager sees "inside the range" or "outside", never figures. On approval the approver's browser opens the person's private details, puts the new pay in, and seals the HR and personal copies plus `{from, to}` for the history.
- **Applying:** at local midnight on the date (the hourly timer), or at once when approved for today or earlier. If the person's private details changed after approval, or the HR key rotated, nothing is overwritten: HR gets "Seal X's new pay again". If the job ended before the date, the change is dropped. The person gets a task and an email without figures.
- **Back-dated:** payroll people get "Pay X the difference from {date}".
- **Payroll:** Changes this period shows, for each change that took effect inside the period, the hours before and after the date at the old and new rate.
- **Screens:** People › Pay changes (`/people/changes`, HR and owners: what waits and what is approved for a later date; approve opens and seals in the browser), the person's page (History: hired, started, moved, each change, reviews, last day, newest first; HR shows the figures; Request a change), and Me (Changes to your job, without figures).

Choices: approvals are tasks rather than a new kind in Needs you, because adding a kind would break the Candid of a returned enum; a record changed after approval waits for HR to seal it again rather than merging in the canister, which can't open it; payroll's export isn't split by rate yet (the hours before and after are shown in Changes this period), filed as #644.

## Moving someone to another place (#524)

Mockup board 63; decision [0072](../decisions/0072-moving-people-between-places.md). Code: `bos_core::moves`.

| Piece | Rule |
|---|---|
| Who | `people.manage` at both places (HR, the owner). Never yourself |
| Dates | First day today to 90 days ahead, after the job started. The old job's last day is the day before |
| Access | Switches at local midnight starting the first day (the new place's zone, or the person's own for a remote job), or at once for today. Grants at the old place itself, for the linked sign-in and invite redeemers (as with a last day). HR moves Staff and Location manager grants as they are; the owner any role they could give; Owner, Admin, custom-role, oversee and future grants stay, with an owner email and task |
| Jobs | Old job's `end_date` set; new job at the new place with the same pay type and remote setting, the title kept unless changed, the manager picked. `job_move` links them; `job_move_grant` keeps each old grant's previous end so a cancel restores it |
| Shifts | At the old place from the first day: removed. The new manager gets a task to schedule the person |
| Timesheets, claims | Nothing moves: each job keeps its own time, so a mid-week move gives one timesheet per place; waiting claims stay with the old place's reviewers |
| Another company | New employer: the mover gets a task to add the payroll ID and private details there |
| Emails | The person and both managers, when they have a work email. The owner when someone else moved access |
| Cancel | Before the first day, by `people.manage` at both places: old job open again, old grants' ends restored, new grant revoked, new job removed, the move's tasks finished. Removed shifts aren't put back |
| Ask | `plan_move` returns the preview and a link that opens the form filled in; nothing is saved |
| Audit | `people.move`, `access.grant.moved`, `people.job.save` (both jobs), `people.move_cancel`, `access.grant.move_cancelled` |
