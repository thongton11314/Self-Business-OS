# 0051. Admins above owners for access and setup; owners run the business

- Status: Superseded by [0088](0088-global-admin-is-the-top-role.md)
- Approved: 2026-12-15 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdKFgtzgnE4q1FLMg1cuQU5s): "Business Owner know how to use, admin know how to configure" and "Admin is ultimate, Owner level is still below Admin level"; decision cards "Choose how to split Owner (uses the app) and Admin (configures it)" (option "Hide settings when an Admin exists") and "Choose what 'Admin above Owner' should mean" (option "Admin controls access and setup")
- Point 5 amended by [0066](0066-owners-always-see-integrations.md): owners always see Integrations
- Amends [0042](0042-owners-only-by-handover-with-confirmed-email.md), [0048](0048-one-role-per-person.md) and [0050](0050-several-owners-and-stepping-down.md)

## Decision

1. **Admins control who is in.** Admins add and remove Admins and Owners. They give Admin on Access or by invite (24-hour wait, as before). They add a co-owner through the co-owner offer (0050: codes, confirmed emails, 24-hour wait). They remove an owner or another Admin with an authenticator code and a 24-hour wait, which any other Admin, or whoever started it, can cancel. The person being removed can't.
2. **Owners run the business**: money, people and approvals keep their owner-only powers. An owner can still hand over their own ownership (0042, 72 hours) and step down (0050). While the organization has an Admin, owners don't give or remove Admins, don't add co-owners and don't remove other owners.
3. **No Admin, no lock-out.** While the organization has no Admin, owners act as Admins for all of the above, so a business is never stuck.
4. **At least one owner and one Admin.** The last owner is never removed. Once there is an Admin, the last Admin is never removed and can't step down.
5. **Settings hidden from owners while an Admin exists.** An owner who isn't an Admin doesn't see Roles, Integrations and Operations in the menus or on Admin while the organization has an Admin. With no Admin they reappear.
6. **Started Owner and Admin grants never end on the Access screen** (or by a role change); only the 24-hour removal or a step-down ends them. Waiting Admin grants can still be cancelled by an Admin.
7. Admins still aren't bankers: no books, bank or approvals (unchanged).

## Why

The owner wants business owners, who aren't technical, to just use the app, and Admins to configure it. Putting Admins on top for access and setup, but not money, keeps separation of duties: one account can't both let people in and move money. The no-Admin fallback and the 24-hour waits keep a business from being locked out or taken over in one step.

## Rejected alternatives

- Admins can do everything, money included: one account could both give access and move money.
- Keep owners on top with an "Advanced" settings link: not what the owner wants.

## Consequences

- Code: `owners::acts_as_admin`; `access::check_admin_rule` on grants, revokes and invites; Admins may assign Admin; `start_admin_removal` (new endpoint); `owner_removal.role` (migration 88); `OwnerRemovalView.removes_admin`; `offer_co_ownership`, owner removals and cancels need an (acting) Admin. Menus and Admin links take a `hide` list for owners while an Admin exists.
- Hosting controllers, the backup identity and cycles are unchanged and stay with the original owner (hosting runbook); a canister upgrade by them is the last resort if every Admin is lost.
- Settings are hidden in the app; the screens themselves still check the same capabilities as before.
