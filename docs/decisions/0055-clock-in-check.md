# 0055. Check who clocks in with Face ID or a photo

- Status: Accepted
- Approved: 2026-12-15 by the owner, on the "Approve the clock-in check mockup (board 56) and its defaults?" card in the project thread, recorded in [#445](https://github.com/thongton11314/Self-Business-OS/issues/445)

## Decision

A place can ask people to prove it's really them when they clock in, to stop staff clocking in for each other (#444, mockup board 56).

| Topic | Decision |
|---|---|
| What is checked | Set per place by an Owner or Admin on Time: Off (the default), Face ID or fingerprint, or a photo. Places below follow the nearest place above that has a setting. |
| Face ID | The app's own passkey for clock-in, set up once per phone with the phone's screen lock (user verification required). The canister checks the signature, a one-time five-minute challenge, the app address, the face or fingerprint flag and the sign counter. Nothing about the face leaves the phone. |
| Photo | A front-camera photo, shrunk to about 30 KB in the browser, kept in the organization canister and deleted after 30 days. Seen only by the person, managers of that place, HR and owners (anyone who reads time there), and each look is audited. No face matching. |
| A failed or skipped check | Never blocks. The clock-in goes through, marked "not checked" with the reason (skipped set-up, Face ID didn't work, camera not working, offline, an older app). Managers see it on Team now and the Timeline. |
| New phones | Allowed. The first clock-in with a second or later passkey is flagged "new phone". |
| Clock-out | Not checked. |

## Why

Buddy punching costs hourly businesses real money, but blocking a clock-in costs more: a person who can't clock in still worked. A flag a manager can look at deters most of it at no friction. Face ID needs no extra hardware and stores nothing personal; the photo is for places with shared or older phones.

## Rejected alternatives

- Face matching on photos: biometric data with legal weight in several states, and a paid service. A person looks instead.
- Blocking clock-in on a failed check: people would lose paid time to a broken camera or a dead battery.
- Using the sign-in passkey (Internet Identity) for the check: the app can't ask Internet Identity for a fresh face check, and a sign-in lasts for days.
- Keeping photos in the files canister: it has no delete, and photos must go after 30 days.

## Consequences

- Face ID proves someone unlocked that phone, and the phone's passcode also counts. It's a deterrent, not proof of identity; the "new phone" flag and the photos cover the rest.
- Face ID works only at this install's own addresses. A custom domain would need adding to the canister's app addresses first. The local browser tests use `BOS_TEST_ORIGIN`, which real installs never set.
- Passkeys stay valid when someone gets a new sign-in link, because a phone's passkeys can sync through iCloud or Google.
- Migration 89 adds the setting, passkeys, challenges, photos and the check on each time entry.
