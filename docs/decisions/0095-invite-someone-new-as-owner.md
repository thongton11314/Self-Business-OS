# 0095. Invite someone new as an owner

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdMAbL1zJt7wsTqpqWCxS7n7): asked "For Invitation where is the 'Owner' missing under 'Role'. Is it overlap with Ownership? How to consolidate", then the decision card "Should Invitations offer Owner as a role for someone new?", option "Yes, as Add owner by invite", and "How about we have a note that to say something that Global Admin, or Owner can select this role for invitation for safeguard". Task [#700](https://github.com/thongton11314/Self-Business-OS/issues/700)
- Amends [0042](0042-owners-only-by-handover-with-confirmed-email.md) (no direct Owner invites) and [0094](0094-add-owner-instead-of-handover.md) point 3

## Decision

1. **Owner is a choice under Role on Invitations.** It is Add owner (0094) for someone who isn't in the app yet, shown to whoever may add owners (owners and Global Admins). A note under the Role picker says so: only an owner or a Global Admin can choose Owner, and only a Global Admin (or an owner while there is none) can choose Global Admin; others don't see these roles.
2. **Same checks as Add owner.** The inviter enters their authenticator code. The link alone gives no access. Within 7 days the person signs in, **confirms the same email address the invite went to**, sets up an authenticator and accepts with a code; they are then an owner at once. Every owner and Global Admin is emailed when the invite is sent and when it's accepted, declined, cancelled or expired. Audited.
3. **One canister path.** Invite as owner, Owners › Add owner and Team › Make owner all end in the same owner offer; the invite only adds the sign-in and email steps in front. The waiting invite shows under "Being added" on Settings › Owners, where the inviter, any owner or any Global Admin can cancel it.
4. Everything else in 0042 stays: an owner needs a confirmed email, owner alerts go only to confirmed addresses, and the last owner is never removed.

## Why

The owner found Owner missing from Invitations and asked how it fits with ownership. Keeping two separate ideas (an invite, then a second Add owner step) was confusing. 0042 refused Owner invites because a typed address could be wrong or someone else's; requiring the invited address itself to be confirmed, plus authenticator codes on both sides, closes that gap, so a forwarded or intercepted link can't make anyone an owner.

## Rejected alternatives

- Keep Owner out of Invitations and explain "invite with another role, then Add owner": two steps for one goal.

## Consequences

- Code: invitations accept `Role::Owner` only through a new owner-invite path that needs the inviter's code and, on redemption, a confirmed email equal to the invited one before the owner offer can be accepted; `nobody_is_invited_as_owner` becomes a test of those checks. Built with #700.
- Board 137 in [design/add-owner-2026-12-17](../design/add-owner-2026-12-17.md).
