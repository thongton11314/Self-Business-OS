# 0099. Moving or changing a sign-in proves the person

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdMAbL1zJt7wsTqpqWCxS7n7): "Go ahead" to adding the invites' verified-email check to Move sign-in, then "I would like to have a safeguard to edit sign-in, like 'Edit' button, and default is just read". Task [#723](https://github.com/thongton11314/Self-Business-OS/issues/723)
- Amends [0043](0043-staff-sign-in-stays-internet-identity.md) (device moves)

## Decision

1. **Move sign-in checks the email.** The new sign-in that opens a move link must have just signed in with Google, Apple or Microsoft, and that provider's verified email must be the person's confirmed email or work email. Then the move finishes at once, as before.
2. **Otherwise it waits to be let in.** With another email or no provider email (a passkey), nothing moves. The person sees that the owner or a Global Admin must let them in, with the ending of their new sign-in ID. Whoever started the move gets a task and an email. On Settings › Access, an owner or Global Admin checks the ending with the person and presses Let in with a fresh authenticator code. The held sign-in and the person being moved can't let themselves in, and a third sign-in opening the same link is refused.
3. **The sign-in ID on a person's page is read-only until Edit.** Changing or clearing an existing link (owner or Global Admin only, as before) needs a fresh authenticator code and is audited (`person.signin_link`). A record's first link, which is how HR connects a new person, is audited and unchanged otherwise.

## Why

A move link carries someone's whole access. Before this, anyone holding a forwarded or intercepted link within its 24 hours could take it, which invites stopped allowing in #394. Editing the sign-in ID by hand had no code, so one mistyped or wrong ID could hand a person's private record to another sign-in.

## Rejected alternatives

- Refuse a move with no email match outright: staff who sign in with a passkey, or whose work email isn't a Google, Apple or Microsoft account, would have no way back in.
- Require a code for a record's first link too: every HR manager would need an authenticator to connect a new hire by hand. Hires who accept an invite are linked automatically anyway.

## Consequences

- Code: `signin_move::redeem` holds unproven sign-ins (`held_by`), `let_in` and `held` added; endpoints `held_sign_in_moves` and `let_in_sign_in_move`; `SignInMoved.held`. `people::check_link` needs a code to change a link. Built with #723.
- Owners are still never moved this way (0043, 0094).
