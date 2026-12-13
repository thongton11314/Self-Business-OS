# Hiring, onboarding and offboarding notes (#77)

Design doc "Onboarding" and "Offboarding", mockup board 11, approval matrix row "Hire or pay rate change".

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

The ingress filter normally drops update calls from callers with no grant in force. A new access kind, `NewHire`, also lets through a caller whose grant hasn't started yet, for `my_onboarding`, `set_hr_task`, `my_profile` and `update_my_profile` only. The core still checks every call: a new hire can tick only their own items and change only their own profile.

## Not in this change

Transfers between places (Release 2), documents and signed policies inside onboarding (the items are ticked; the documents go through Files), pay changes, and re-sending an expired invite (an approved hire's invite lasts seven days, like any invite; HR can send a new one from Invitations).
