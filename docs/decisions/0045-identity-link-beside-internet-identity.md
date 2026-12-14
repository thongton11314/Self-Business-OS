# 0045. Keep a provider-neutral identity link beside each Internet Identity sign-in

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project chat ("Sure, if this is the best recommendation do it, then there is no single point of failure"), for issue [#384](https://github.com/thongton11314/Self-Business-OS/issues/384)
- Builds on [0043](0043-staff-sign-in-stays-internet-identity.md) and [0042](0042-owners-only-by-handover-with-confirmed-email.md). The rest of #384 (one-tap buttons, email-locked invites, the staff Today screen, time-off requests) still waits for the owner.

The flow for everyday sign-in, a lost phone, a move off ICP and owner recovery is drawn in [sign-in-resilience.md](../design/sign-in-resilience.md).

## Decision

- Sign-in on ICP doesn't change: people sign in with Internet Identity (Google, Apple, Microsoft or a passkey), and the app trusts only the Internet Identity principal. The owner stays on Internet Identity with passkeys.
- Next to each person's principal the app also keeps an **identity link**: which provider they joined with (Google, Apple, Microsoft or passkey), and an email that provider verified. It comes from Internet Identity's identity attributes (a provider-scoped `verified_email`, checked in the canister with the `identity-attributes` library: Internet Identity's signature, our own frontend origin, a recent timestamp and a single-use nonce from the canister). For someone who joined with a passkey, the link is the email they confirm on Me (0042).
- The link is refreshed when the person signs in again with their provider, and its history is kept, so a changed address can be traced.
- The link is never used to sign anyone in on ICP. It exists so that, if the app ever moves off ICP, people can be matched to their history with the same Google, Apple or Microsoft button there, without re-invites.
- Any future matching on another host must need more than the email alone: the same provider, the email still verified by that provider, and a one-time confirmation (a link to that mailbox or a manager's OK), because work email addresses can be given to someone else.

## What Internet Identity exposes (checked 2026-12-14)

The [identity attributes guide](https://docs.internetcomputer.org/guides/authentication/identity-attributes.md) lists `name`, `email` and `verified_email`, optionally scoped to one source as `openid:<provider-url>:<key>` (Google, Apple, Microsoft) or `sso:<domain>:<key>`. It doesn't offer the provider's account ID (the OpenID `sub`). So the link is the provider plus its verified email, not the provider's account ID. That is enough to match Gmail, iCloud and personal Microsoft accounts, whose addresses don't move to another person. Work addresses can be reassigned, which is why matching needs the extra confirmation above.

## Single points of failure

| Single point of failure | After this decision | Recommendation |
|---|---|---|
| People's identities exist only in Internet Identity | Removed: each person also has a provider and verified email the app holds | This record |
| Internet Identity itself is down | Remains while on ICP: nobody can sign in until it's back | Accept; it's run by the ICP network. The link only helps after a move |
| A staff member loses their phone or account | Covered by the new-device link (#376) | None |
| The owner's own Internet Identity | Remains | Two or more passkeys and the recovery phrase (0003); the offline backup controller key in the go-live check (#33) |
| Data hosted only on ICP | Partly covered by the nightly encrypted export to the owner's cloud drive (#227) | Keep the nightly export running; a restore-to-cloud path is separate work, not started |
| Sealed fields (pay rates, date of birth, home address) can only be opened with ICP vetKeys | Remains: an export carries them still sealed, so off ICP they couldn't be read | Owner decision later: an owner-held recovery copy of those fields (for example to the same age key as the export). Not part of this change |
| The app's code runs only as ICP canisters | Business rules are plain Rust with no ICP code (design doc, architecture) | Keep that rule, so a move means a new host layer, not a rewrite |

## Why

The owner wants no single point of failure. Keeping a provider-neutral link costs little now and avoids re-inviting everyone in a move later, while sign-in on ICP keeps trusting only Internet Identity, so security doesn't change.

## Rejected alternatives

- Store the provider's account ID (`sub`): Internet Identity doesn't give it to apps.
- A second sign-in system beside Internet Identity now (Auth0, Keycloak and the like): another server, cost and attack surface, for a move that may never happen.
- Doing nothing: a move would mean re-inviting everyone and losing the link to their history.

## Consequences

- New personal data: provider and verified email per person, with history. It goes in the data map (`privacy::DATA_MAP`, [privacy-notes.md](../design/privacy-notes.md)) and stays with the staff records. Only the person, the owner and HR see it.
- New canister pieces: `_internet_identity_sign_in_start` and `_internet_identity_sign_in_finish`, the `identity-attributes` crate (checked by `cargo deny`), and a configured trusted signer and frontend origins per install.
- Built with the sign-in work in #384, once the owner answers it. A full data export or restore for a move is out of scope.
