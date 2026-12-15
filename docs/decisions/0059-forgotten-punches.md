# 0059. Forgotten clock-ins and outs: undo, fixes, busy days, automatic clock-out and reminders

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread ("Go ahead" on missed-punch requests and the "Still working?" nudge with an Admin-set limit defaulting to 12 hours; shift reminders 10 minutes before and 5 after; location reminders that ask first; "Great idea, go ahead" on flagging busy days instead of a cap and a one-minute undo; "approve ahead based on your best recommendation"). Mockup boards 58 and 59.

## Decision

| Topic | Decision |
|---|---|
| Cap on clock-ins | None. A day with more than N clock-ins and outs at a place (default 6) is flagged on the Timeline and sent to the managers there as a task, once. Nobody is ever stopped. |
| Undo | For one minute after a clock-in or clock-out, the person can take it back. A clock-in is removed; a clock-out reopens the shift. Audited, and it doesn't count toward the day's punches. |
| Fix my time | Staff ask for new times on one of their entries, or for a shift they didn't clock, with a required reason, up to N days back (default 7). Someone who manages time at the place approves it (the times change then) or sends it back with a note. Nobody approves their own. |
| Automatic clock-out (#460) | After N hours (default 12, 4 to 24) the shift is clocked out at the limit and flagged until fixed, with a "Still working?" reminder 2 hours before. Never paid silently. |
| Shift reminders (#461) | Need work schedules: a simple weekly plan per place. Reminders 10 minutes before a shift and 5 minutes after it ends, as tasks and email first; phone notifications wait on a separate decision about web push (a signing key in the canister). |
| Location reminders (#461) | Opt-in, checked on the phone only while the app is open (iPhones don't allow web apps to watch location in the background). The location never leaves the phone. |
| Who sets the numbers | Owners and Global Admins (`org.manage`), for the organization or one place; places below follow. |

## Why

Real days have split shifts, breaks and errands, so a hard cap would block people at the worst moment. Flags and an approval step keep hours right without stopping anyone, which is how Homebase, Deputy and When I Work handle it.

## Rejected alternatives

- A hard limit on clock-ins per day: blocks real work and leaves the manager fixing records anyway.
- Letting staff change their own times: payroll needs a second person.
- Automatic clock-out without a flag: pays a guess silently.

## Consequences

- Migration 92 adds `clock_rule` and `time_fix` (#459); migration 93 adds `time_entry.auto_closed` and `nudged_at_ns` for the automatic clock-out (#460), run by the hourly timer.
- Migration 94 adds `shift` (#461); reminders run every 5 minutes. Web push for reminders is a separate owner decision before it is built ([#468](https://github.com/thongton11314/Self-Business-OS/issues/468)); until then reminders go as tasks and email.
