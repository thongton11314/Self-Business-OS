# 0048. One role per person: invites are for new people, roles change in Access

- Status: Superseded by [0082](0082-a-role-for-each-place.md)
- Approved: 2026-12-14 by the owner, in the project thread (decision card "Choose how invites treat people who already have a role", option "One role per person"), recorded in [#406](https://github.com/thongton11314/Self-Business-OS/issues/406)

## Decision

1. Each person holds one role. The same role at several places is still one role (a location manager for Austin and Dallas).
2. An invite only works for someone new. The owner, or anyone with a role now or starting later, who opens an invite for a different role is refused: nothing changes, the invite stays open, the refusal is audited, and the inviter gets a task that opens Access ("Alex already works here as Staff at Austin. Change their role in Access instead of inviting them"). The owner never takes another role.
3. A role changes in Access with **Change role**. It gives the new role like any grant and ends the old grant at the moment the new one starts, so nobody holds both. Admin changes wait 24 hours, as do HR and posting roles given by anyone but the owner (0028); the person keeps their old role until then, and cancelling the waiting change puts the old role back as it was. Audited with before and after; the owner is emailed like any grant; it needs an authenticator code where the role requires one.
4. Nobody changes their own role, and the owner role changes only by the handover (0042).
5. People who already hold two roles are listed on Access under "More than one role" for the owner to tidy. Nothing is removed automatically.

Mockup: board 52 on the [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) canvas.

## Why

The owner noticed that a Staff invite opened while signed in as the owner could stack a Staff role on the owner's account, and asked that admin and staff roles not overlap. One rule ("invites are for new people; roles change in Access") is the easiest to explain to staff, closes that gap, and keeps separation of duties (0030) without a table of allowed role pairs.

## Rejected alternatives

- Allow safe pairs only (block Owner, Admin or CPA plus anything, warn before others): more flexible, but a table of pairs to explain, test and keep in step with custom roles.
- Keep roles adding up and rely on the email lock and "Let in" (#394): still lets an existing account collect a second role.

## Consequences

- `invitations::redeem` and `let_in` refuse a second role (`ON_TEAM`); `access::change_role` and the `change_role` endpoint (#407). Migration 83 keeps which grant a change replaced.
- Direct grants on the Access screen are unchanged; the "More than one role" list shows any stacking they cause.
- Supersedes nothing. Extends 0046 Q2 (email-locked invites).
