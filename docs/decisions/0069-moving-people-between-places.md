# 0069. Moving people between places, and HR moves their access

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread: mockup board 63 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt) ("Approve as drawn": only HR at both places or the owner moves someone), then decision card "When HR moves someone, may HR also move that person's app access to the new place?" (option "Yes, same role only"). Tracked in #524.

## Decision

1. A person's current job moves to another location, office or company from a first day, up to 90 days ahead (today allowed). The old job ends the day before and a new, linked job starts on the first day. Both stay on the person's page with the move.
2. Who: anyone with `people.manage` at both places (HR there, the owner). Location managers don't move people, and nobody moves themselves.
3. Access moves at the new place's local midnight starting the first day (the person's own zone for a remote job): the old grant ends and the new one starts at the same instant. No timer is involved.
4. **HR moves access with the same role only.** HR, who can't give access otherwise, moves the person's Staff and Location manager access at the old place to the new place, unchanged. Owner, Admin, custom-role, oversee-mode and not-yet-started access never moves this way. Anyone else, the owner included, moves only a role they could give there now. What isn't moved stays, and the owner is emailed and gets a task to review it, as with a last day (#197). The owner is emailed about access someone else moves.
5. Shifts at the old place from the first day are removed; the new manager gets a task to schedule the person. Timesheets split by place on their own (each job has its own), so a mid-week move gives one timesheet per place.
6. Another company is a new employer: the mover gets a task to add the payroll ID and private details there (both are kept per company).
7. Until the first day the move can be cancelled, which puts the old job and access back and removes the new ones. Removed shifts aren't put back.

## Why

The owner approved board 63 and chose that HR moves access, so a move is one step and nobody is left without access on their first day. Keeping it to the same role means HR never hands out a role it didn't already approve: anything stronger still needs the owner or an Admin.

## Rejected alternatives

- The owner confirms access after every move HR records: safer on paper, but the person can't clock in at the new place until the owner acts.
- Location managers start moves for HR to approve: moves are rare; can be added later.

## Consequences

- Code: `bos_core::moves` (one guarded core function used by the screen, the endpoints and Ask's `plan_move`), migration `0097_job_moves`, endpoints `preview_move`, `move_person`, `cancel_move`, `person_moves`.
- Screen: "Move to another place" on a current job on the person's page (People), with "What happens" from `preview_move`; an Ask link opens it filled in (`/admin/people?person=&move=&to=&day=`).
- Notes: [hiring-notes.md](../design/hiring-notes.md#moving-someone-to-another-place-524).
- Not built: copying a person's sealed private details to the new company in the browser (HR re-enters them from the task); a reminder email the day before.
