# 0049. Staff never see ICP: provider buttons first, passkey tucked away

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project thread (decision card "How should the face/fingerprint (passkey) button work for staff?", option "Tuck it away", then "Go ahead" on [PR 422](https://github.com/thongton11314/Self-Business-OS/pull/422)), recorded in [#421](https://github.com/thongton11314/Self-Business-OS/issues/421)

## Decision

1. Staff sign in with Google, Apple or Microsoft. Each button goes straight to that provider and skips Internet Identity's own chooser (`openIdProvider`).
2. The passkey choice is a small "I joined with a passkey" link under those buttons. It stays the big button on a device that last signed in with a passkey. It is never offered on invite screens.
3. Internet Identity's screen shows the app's name and logo (`/.well-known/ii-app-metadata`). The Internet Identity step itself stays; it is the identity provider (0046).
4. The raw sign-in ID shows on Me only to Owner and Admin. Everyone else finds it under "Technical details".
5. The join screen and "Can't sign in?" tell people they don't need an account anywhere else.
6. ICP words (cycles, canister, principal) stay on admin-only screens only.

## Why

The owner worried that staff who see Internet Identity will go and set up an "ICP account" instead of using the email account their invite went to. Only the passkey path shows Internet Identity's chooser, with its "Create new identity" button, because `@icp-sdk/auth` has no way to open the passkey prompt directly. On an iPhone, Apple sign-in already uses Face ID.

## Rejected alternatives

- Keep the passkey as a full button: "Use my phone's face or fingerprint" sounds like the easiest choice and leads to Internet Identity's chooser.
- Remove the passkey: anyone who joined with one would need a new-device link from their manager.

## Consequences

- A staff member who creates an identity on Internet Identity directly gets no access. Email-locked invites (0046) need the invited email's provider, so the app asks them to use that account.
- New sign-in or join screens follow the same rule: no ICP words for non-admins.
- Code: `frontend/src/pages/SignInPage.tsx`, `frontend/src/pages/ScreenPages.tsx`, `frontend/scripts/ii-origins.mjs` and `frontend/public/_headers`.
