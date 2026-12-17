# 0043. Staff sign in with Internet Identity, with text invites and device moves

- Status: Accepted
- Approved: 2026-12-14 by the owner, on the decision card "Choose how staff with only an email or phone sign in" in the project thread ("Keep Internet Identity, smooth it"), for issues #375 and #376
- Amended by [0099](0099-sign-in-changes-prove-the-person.md): a move link now needs the person's verified email, or is let in by the owner or a Global Admin with a code
- Builds on [0001](0001-platform-icp-rust.md) (Internet Identity 2.0 sign-in) and [0042](0042-owners-only-by-handover-with-confirmed-email.md)

## Decision

- Staff keep signing in with Internet Identity 2.0: Google, Apple, Microsoft, or a passkey (Face ID or a fingerprint on their phone). They need no ICP knowledge, wallet or tokens. The app runs no passwords and no email or SMS codes.
- Someone with only a phone number joins from an invite link sent by text message from the inviter's own phone, or by scanning the QR code (#375). The app sends no texts and stores no phone numbers for this.
- When a person loses the only device they sign in with, the owner moves their access and directory record to their new sign-in with a one-time link (#376). The old sign-in loses all access. Owners recover through their own Internet Identity recovery methods or the hosting runbook, not this.
- A confirmed email stays required only to own the organization or take it over (0042).

## Why

Internet Identity already lets staff join with what they have, keeps passwords and one-time codes out of the app, and costs nothing. Two gaps remained: phone-only staff had no easy way to receive a link, and a lost device meant a fresh invite that lost the person's history.

## Rejected alternatives

- App-run email or SMS sign-in codes: weaker (mailbox takeover, SIM swap), a store of identities to protect, and a monthly cost for texts.
- Leaving it as it was: works, but a lost phone meant starting over.

## Consequences

- Invite cards get "Send by text" and "Share" (#375).
- The owner gets a "New device" action in Admin, Access (#376).
