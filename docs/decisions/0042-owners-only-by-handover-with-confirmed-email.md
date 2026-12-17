# 0042. Owners only by handover, with confirmed emails

- Status: Accepted (no direct Owner invites amended by [0095](0095-invite-someone-new-as-owner.md): an owner invite is Add owner with the invited email confirmed)
- The handover amended by [0094](0094-add-owner-instead-of-handover.md): owners are added (Add owner), not handed over
- Approved: 2026-12-14 by the owner, on the decision card "Require a confirmed email before anyone can become an Owner?" in the project thread ("Yes, and no direct Owner invites"), for issue #369
- Amends [0038](0038-release-2-access-and-sharing.md) (ownership handover)

## Decision

- Nobody is granted or invited straight in as Owner. A new owner comes in only by the ownership handover (Admin, Owner): authenticator codes on both sides and a 72-hour wait that either side can cancel. The first owner of a new install still comes from the hosting runbook's one-time owner invite.
- Email addresses are proven by a one-time link: a signed-in person types the address to confirm (Me suggests their work email), a link valid for 24 hours goes to it, and opening it while signed in as that same person confirms it. The confirmed email belongs to the person's sign-in, not the staff directory: nobody else, HR included, can change it, and it changes only when the person confirms another address.
- A handover needs both the current owner's and the new owner's emails confirmed to start, and the new owner's to accept. Owner alerts go only to an address the owner has confirmed.
- The app still refuses to remove the last owner.

## Why

An Owner can do everything, including handing the business away. A typed address can be wrong or someone else's, so the alerts and handover notices that protect the owner might go nowhere. One audited path in, with a proven mailbox on both sides, leaves the fewest ways to lose or hijack the business.

## Rejected alternatives

- Confirmed emails but keep direct Owner invites: two ways in to watch instead of one.
- Keep it as it was: addresses trusted as typed.

## Consequences

- Email sending must be set up (Integrations) for confirmation links to arrive.
- An owner who hasn't confirmed their email can't start a handover or move owner alerts until they do; existing alert addresses keep working until changed.
- Open Owner invites made before this can no longer be redeemed.
- Staff don't need a confirmed email; it is required only to own the organization or take it over.
