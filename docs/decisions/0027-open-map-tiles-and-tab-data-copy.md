# 0027. Open map tiles allowed; screen data kept for the open tab only

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the [project chat](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd) ("169 and 182, just follow your recommendation base on our decision and system"). The owner's words are copied on [#169](https://github.com/thongton11314/Self-Business-OS/issues/169) and [#182](https://github.com/thongton11314/Self-Business-OS/issues/182)

## Decision

| # | Question | Answer |
|---|---|---|
| 1 | Allow the open map's tiles in the browser security policy (#169)? | Yes: `https://tile.openstreetmap.org` is added to `img-src`, images only. No other host. |
| 2 | Keep a copy of screen data in the browser between page loads (#182)? | For the open tab only, in `sessionStorage`. Closing the tab, signing out, the session ending or another person signing in wipes it. Nothing is kept on the device after the tab closes (#183). |

## Why

1. Decision 0020 #3 keeps the open map as the admin's fallback to Google, and it can't show tiles without this host. Browsers contact OpenStreetMap only when an admin chose the open map.
2. Reloads and tab switches on phones are where the app feels slow; a tab-only copy gives that speed back and leaves nothing on shared store devices.

## Rejected alternatives

- Any wider image policy (for example all of `*.openstreetmap.org`): not needed.
- Keeping screen data on the device in IndexedDB (#182 option 2): faster next morning, but readable on an unlocked shared device. It can come later for owner-only devices as a new decision.
- No copy at all (#182 option 3): every reload waits on the canister.

## Consequences

- `frontend/public/_headers` gains one `img-src` host (#169).
- #183 adds a sessionStorage persister for TanStack Query, keyed to the signed-in person and the release, and cleared on sign-out (also part of #202).
