# 0066. Owners always see Integrations, even when an Admin exists

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdMm36iNRNva6M4jqsMgsLf9): decision card "Choose whether owners should always see Integrations, even when an Admin exists" (option "Always show Integrations to owners")
- Amends [0051](0051-admins-above-owners-for-access-and-setup.md) point 5

## Decision

An owner sees the Integrations link in the menu (Admin group) and on the Admin page at all times. Roles and Operations stay hidden from an owner who isn't an Admin while the organization has an Admin, as 0051 says.

## Why

On staging the owner couldn't find Integrations to paste the Plaid sandbox and Google Maps keys (#505). The only Admin there was the test-scenario runner, so 0051 hid the page. But [0020](0020-integrations-and-test-merges.md) and [integrations.md](../integrations.md) say the owner pastes every outside-service key on Integrations, so hiding it from the owner contradicts that.

## Rejected alternatives

- Keep 0051 as is: the owner would need the page's address, or an Admin to paste keys the owner holds.
- Remove the test Admin on staging: fixes staging only; production would hit the same gap.

## Consequences

- Code: `SETTINGS_SUBS` in `frontend/src/nav/menus.ts` lists only Operations; `adminLinks` in `frontend/src/pages/AdminPage.tsx` shows Integrations to owners and Admins whatever the Admin count. No canister change: the page already checked `integrations.manage`, which owners hold.
- #505.
