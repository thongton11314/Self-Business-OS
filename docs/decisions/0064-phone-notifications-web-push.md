# 0064. Phone notifications by web push, with the app's key in the canister

- Status: Accepted
- Approved: 2026-12-15 by the owner, in [#468](https://github.com/thongton11314/Self-Business-OS/issues/468) (option 1), confirmed in the project chat ("Go ahead all with your recommendations on behalf of my approval")

## Decision

Shift reminders and the "Still working?" nudge (decision [0059](0059-forgotten-punches.md)) also go to phones by standard web push, built into the organization canister (#487):

| Part | What we do |
|---|---|
| Key | One VAPID key pair (P-256) for the app, made by the canister from `raw_rand` the first time someone turns notifications on. The private half stays in the canister's database and no endpoint returns it. |
| Opt-in | Per phone, on Me ("Turn on notifications on this phone"). The browser asks permission; the app's worker `/sw.js` subscribes. Each person keeps up to 5 phones and sees, tests and removes only their own. |
| Sending | One non-replicated HTTPS outcall per notification per phone, from a one-shot timer (no idle polling). Content is encrypted to the phone (RFC 8291 `aes128gcm`) and signed with the key (RFC 8292). |
| Where to | Only Google (FCM), Mozilla, Apple and Microsoft push service addresses are accepted. |
| Failures | 404/410 removes the phone; 429/5xx/no answer retries after 1, 5 and 15 minutes, then drops; a notification older than an hour is dropped. |
| Text | Title and a short line plus the page to open (`/today`); never pay or personal data. |

Tasks and email keep going as before: a push is an extra nudge, never the only one.

## Why

- Reminders only help if they reach the phone when the app is closed, and email is slow to notice on a shift.
- Keeping the key in the canister means no outside service, no key in GitHub or chat, and no per-message fee.
- Cost is small: about one non-replicated outcall (~9M cycles measured, `docs/icp-playbook.md`) per reminder per phone, and only for people who turned it on.

## Rejected alternatives

- Not now (tasks and email only): reminders would keep being missed.
- An outside push provider: another key for the owner to paste, possible fees, and the reminder text passes through a third party.

## Consequences

- iPhone needs iOS 16.4+ with Business OS added to the Home Screen; Me explains this.
- A notification shows on the lock screen, so its text stays free of private data.
- Other task kinds could use `bos_core::push::notify` later; each needs its own owner OK on what it says.
- Rotating the key would sign phones out of notifications (their subscriptions are tied to it); no rotation is built.
- Code: `canisters/organization/core/src/push.rs`, `canisters/organization/src/push_api.rs`, `frontend/public/sw.js`, `frontend/src/time/PhoneNotifications.tsx`, migration 95.
