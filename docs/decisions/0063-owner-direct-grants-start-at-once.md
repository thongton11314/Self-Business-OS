# 0063. The owner's direct access grants start at once

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread: "'The role takes effect 24 hours after you grant it' Change to immediately", then decision card "Make role grants start immediately: for whom?" (option "Owner's grants start at once"). Tracked in #478.

## Decision

1. Access the owner gives directly to a sign-in ID (the access screen, `grant_access`) starts at once, Global Admin included.
2. Global Admin and Owner access given by anyone else still starts 24 hours later and can be cancelled until then (0003 #9). HR and posting roles given by anyone but the owner still wait too (0028 #2).
3. Invite links and sign-in moves still wait 24 hours, even when the owner starts them, because someone else holds the link.
4. The owner is still emailed about every Global Admin grant they make, so a stolen owner session is noticed.

This changes 0003 #9 for the owner's direct grants only.

## Why

The owner is the root of trust, so delaying their own grants protected little and slowed real work. The scenario runner on staging was one example. The wait still does its main job: a stolen Admin sign-in can't hand out powerful roles before the owner hears about it.

## Rejected alternatives

- All grants start at once: a stolen Admin sign-in could give Admin, HR or posting roles instantly.
- Keep the 24-hour wait for everyone: the owner asked for their own grants to start immediately.

## Consequences

- `access::grant_direct` is the owner-aware path; `access::grant` (invites, fixtures) and `grant_unchecked_admin` (sign-in moves) keep the delay.
- The access screen's help text says which grants start at once.
