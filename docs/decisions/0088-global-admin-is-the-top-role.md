# 0088. Global Admin is the top role and holds every Owner permission

- Status: Accepted
- Point 3 amended by [0093](0093-add-owner-instead-of-handover.md): owners as well as Global Admins add and remove owners, and ownership is added, not handed over
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdJzoL9PiX79DVTur7MV4kK6): "I want Global Admin can inherit all permission from owner", and the decision card "Should Global Admin include every Owner permission (money, people, approvals) as the top role?", option "Yes, for the whole product" (money actions still ask for an authenticator code); then, asked about the side effects: "1. Right away. 2. Owner has mostly everything, except setting, setting requires understanding technology. Global admin have all permissions."; issue [#666](https://github.com/thongton11314/Self-Business-OS/issues/666)
- Later the same night, decision card "Let one person be both Owner and Global Admin, so Thanh holds both?", option "Yes, allow Owner + Global Admin" (point 9)
- Supersedes [0051](0051-admins-above-owners-for-access-and-setup.md) (its points 1 to 6 carry over below; point 7 is dropped); amends [0082](0082-a-role-for-each-place.md) point 4

## Decision

**The role model in the owner's words:** Global Admin has all permissions. The Owner has almost everything, except the technical settings, which need someone who understands the technology.

1. **Global Admin holds every Owner permission.** Money, people, approvals, payroll, budgets, reviews, access review, bank and card accounts, freeze, the export key, Ask's spend limit, automatic top-up, authenticator settings and resets, sign-in moves and owner-only role permissions: whatever the owner may do in the app, a Global Admin may do too. Approval limits don't apply to them, as for the owner. Their own access grants start at once, as the owner's do (0063).
2. **Global Admins control who is in** (0051 point 1, unchanged). They add and remove Global Admins and owners, give Global Admin on Access or by invite, add co-owners through the co-owner offer (0050), and remove an owner or another Global Admin with an authenticator code and a 24-hour wait that any other Global Admin, or whoever started it, can cancel.
3. **Ownership itself stays with owners.** Only an owner hands over their ownership (0042, 72 hours) or steps down (0050). The last owner is never removed. While the organization has a Global Admin, owners don't give or remove Global Admins, don't add co-owners and don't remove other owners (0051 point 2).
4. **No Global Admin, no lock-out** (0051 point 3). Owners act as Global Admins while there is none.
5. **At least one owner and one Global Admin** (0051 point 4). Once there is a Global Admin, the last one is never removed and can't step down.
6. **Settings hidden from owners while a Global Admin exists** (0051 point 5, as amended by 0066: owners always see Integrations). Started Owner and Global Admin grants end only by the 24-hour removal or a step-down (0051 point 6).
7. **Money actions still ask for an authenticator code.** A Global Admin needs a fresh code before a high-risk action whenever the Owner role requires codes, even if the Global Admin role's own setting is off.
8. **Unchanged for everyone:** nobody approves their own items (except 0083's marked self-approval for a company's only bookkeeper); nobody changes their own roles; the owner is still emailed about Global Admin grants, role permission changes and turned-off codes.

9. **Owner and Global Admin may be held together.** One person can be both, for example the legal owner who also runs the settings. Apart from that pair, Owner, Global Admin and CPA stay a person's only role (0082 point 4); no other role is stacked on them. Holding both adds no permission beyond Global Admin's; the person is an Owner for handover, co-owner and removal rules and a Global Admin for access and settings. A Global Admin gives Global Admin to an owner on Access, as for anyone else; nobody gives it to themselves.

## Why

The owner wants the person who runs the app to be able to do everything, without a second account. Under 0051 a Global Admin set up access but couldn't touch money or approvals, so the owner, working as Global Admin, couldn't run the business from that account. The owner accepted that one account can now both let people in and move money; authenticator codes on money actions, the 24-hour removals and the owner's emails stay as the checks on a stolen session.

## Rejected alternatives

- Keep 0051 (Global Admin for access and setup only): the owner asked for the top role to include everything.
- Global Admin gets Owner permissions only for the owner's own account (staging only): leaves production different from staging and doesn't match "for the whole product".
- Merge Owner into Global Admin: loses who legally owns the business, the handover and the co-owner flows.

## Consequences

- Code: `Role::Admin.caps()` is every capability; `Role::is_top()`; an Admin grant (given in operate mode) covers both modes in `access::grant_covers`, standing for the owner's oversee and operate pair. Owner powers go through `ops::has_owner_powers`; `ops::is_owner` stays for ownership and for who is emailed. Owner-approval tasks (cash closes over the allowance, hires outside the pay range, access left after a move or a leaver) go to owners and Global Admins (`ops::top_principals`). `mfa::needs_code` treats a Global Admin as needing a code when the Owner role does. No migration, no Candid change.
- 0083: a Global Admin may approve any company's books but doesn't count as a second bookkeeper (`self_approval::bookkeepers` skips Admin grants), so a solo owner keeps self-approving. The owner chose this on the decision card "Should a Global Admin count as a second person on the books?" (option "No, owner still self-approves", 2026-12-17).
- What the Owner doesn't have today, checked against the role model: only the technical settings hidden while a Global Admin exists (Roles and Operations, point 6) and the access powers in point 2 (giving or removing Global Admins, adding co-owners, removing other owners). Every capability is the Owner's (`cap::ALL`).
- Screens: a Global Admin sees the Owner's menus (Money, Payroll, Access review) and owner-only buttons. No new screens.
- Hosting controllers and the backup identity outside the app stay with the original owner (hosting runbook); unchanged.
- Production gets this only with the next deploy the owner approves.
