# 0094. Add owners instead of handing ownership over

- Status: Accepted (point 3 amended by [0095](0095-invite-someone-new-as-owner.md): Owner can be picked on Invitations for someone new)
- Approved: 2026-12-17 by the owner, in the project thread: decision card "Who can add and remove owners?", option "Owners and Global Admins" (Q1); then, in the project chat, "Handing over: no need 72 hours" (Q2), "Removing an owner: Good" (Q3) and "New owner: Start right away" (Q4). Questions in [#701](https://github.com/thongton11314/Self-Business-OS/issues/701)
- Asked for: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdMAbL1zJt7wsTqpqWCxS7n7): "not handover ownership, but add ownership, and business requires at least one owner, owner can be multiple owner"; "similar to Global Admin, it can be multiple global admin right? One Global Admin can also add another to be global admin"; "from the member/staff list I global admin can promote other right?". The owner agreed to these safeguards: the last owner can't be removed or leave; adding needs the adder's authenticator code and the new owner accepts by email; removing another owner has a short wait the person is told about and can object to; handing over becomes adding the new owner, then stepping down. Task [#700](https://github.com/thongton11314/Self-Business-OS/issues/700).
- Amends [0042](0042-owners-only-by-handover-with-confirmed-email.md), [0050](0050-several-owners-and-stepping-down.md) and [0088](0088-global-admin-is-the-top-role.md) point 3


## Decision

1. **A business has one or more owners, always at least one.** There is no single owner and no handover. Admin › Owner becomes **Owners**: the owners and the Global Admins in two lists, one **Add owner** button, and Remove, Step down, Cancel and Object on the rows (boards 133 to 135).
2. **Add owner.** Any owner or any Global Admin (Q1) picks someone who already has access and has confirmed their email, and enters their own authenticator code. The person is emailed a link and sees the offer in the app; they accept with their own authenticator code within 7 days, or decline. They become an owner **as soon as they accept** (Q4); there is no wait after acceptance, because both sides have entered an authenticator code. Until they accept, the adder, any other owner or any Global Admin can cancel the offer. Every owner and Global Admin is emailed when it starts, is accepted, is cancelled and is done. Audited.
3. **No direct Owner grants or invites** (0042, unchanged). Add owner is the only way in, apart from the first owner of a new install (hosting runbook).
4. **Their earlier role ends when they become owner** (0048), except Global Admin, which stays (0088 point 9: Owner and Global Admin may be held together).
5. **Handing over is two steps: add, then step down.** The 72-hour full handover is removed (Q2). Adding the new owner is done once they accept; stepping down then takes 24 hours. There are two owners in between, so neither step can strand the business.
6. **Removing another owner.** Any owner or any Global Admin (Q1) starts it with an authenticator code; it takes effect after **24 hours**. The person being removed is emailed at once and sees a banner with the time left and an **I object** button. Objecting emails every owner and Global Admin and marks the removal "objected"; it doesn't stop it (Q3). Whoever started it, any other owner or any Global Admin can cancel. The person leaving chooses, or is given, what they keep afterwards: Global Admin, their earlier role, or nothing.
7. **Stepping down.** An owner steps down with an authenticator code; it takes effect after 24 hours, and they can cancel it until then. Other owners and Global Admins are emailed.
8. **At least one owner, always.** A removal or step-down can't start, and doesn't take effect, if no other owner would remain, counting removals and step-downs already waiting. The last owner sees "You're the only owner. Add another owner before you step down."
9. **Global Admins: unchanged.** Any number of Global Admins. Any Global Admin gives Global Admin to anyone with access on Settings › Access, starting at once with the owners emailed (0063 as widened by 0088; an invite link still waits 24 hours), and removes another with a code and a 24-hour wait; the last one can't be removed or step down (0050 point 1, 0088 points 2 and 5).
10. **Promote from the Team list.** Each person's row on People › Team gets a role menu with **Make Global Admin** and **Make owner**, shown only to those allowed. Make Global Admin shows for Global Admins (and owners while there is none, 0088 point 4) and is the same direct grant as on Settings › Access (starts at once, owners emailed). Make owner shows for owners and Global Admins (Q1) and opens Add owner with that person picked. The canister runs the same checks either way (board 136).
11. **Hosting stays outside the app.** Canister controllers, the backup identity and cycles move only by the hosting runbook (0050 point 7, unchanged).

## Why

The owner thinks of ownership the way they think of Global Admin: something several people can hold, added by one of them. "Hand over" suggests giving the business away in one step, which is the riskiest thing the app can do. Adding first and leaving second keeps a working owner the whole time, and every step keeps 0042's protections: authenticator codes, proven email addresses, a wait that anyone else can cancel and emails to everyone.

## Rejected alternatives

- Keep the 72-hour handover beside Add owner (Q2 option B): two ways to do one thing, and the riskier one.
- Let the person being removed cancel their own removal (Q3 option C): safest against a hostile co-owner, but a partner who has left could never be taken off (why 0050 chose otherwise).
- Owners can't add owners while there is a Global Admin (Q1 option B, today's 0088 point 3): the owner chose owners and Global Admins.
- A 24- or 72-hour wait after the new owner accepts (Q4): the owner chose "start right away".

## Consequences

- Code: the co-owner offer (`offer_co_ownership`) becomes Add owner, is allowed to owners as well as Global Admins (Q1) and takes effect on acceptance (Q4); owners may also start removals of other owners while a Global Admin exists (0088 point 3 amended); `start_ownership_handover` stays in Candid but refuses new full handovers; owner removals gain an objection (likely a migration adding `objected_at` and `objected_by` to `owner_removal`, and a new `object_to_owner_removal` method); step-down gets its own wait like a removal. Candid changes are additions only.
- A handover already open when this ships finishes or is cancelled under the old rules.
- The staging-only make-owner workflow (0087) is unchanged.
- Screens: Admin › Owner is renamed Owners (route `/admin/owner` kept); People › Team rows get a role menu for those allowed. Boards 133 to 136 in [design/add-owner-2026-12-17](../design/add-owner-2026-12-17.md).
- Production gets this only with a deploy the owner approves.
