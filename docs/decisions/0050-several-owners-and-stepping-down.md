# 0050. Several owners and admins, with 24-hour co-owner changes and stepping down

- Status: Accepted
- Points 2 and 3 amended by [0094](0094-add-owner-instead-of-handover.md): owners are added (Add owner), not handed over
- Approved: 2026-12-15 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdKFgtzgnE4q1FLMg1cuQU5s): "let upgrade to multiple admin, and owner for tenants", the decision card "Approve this co-owner design, and pick who can remove an owner?" (option "Approve, any owner can remove"), then "Let do 24h waits is fine" and "if tenants admin and owner can give up their ownership as well, but require to have at least one left". Recorded in [#432](https://github.com/thongton11314/Self-Business-OS/issues/432)
- Amends [0038](0038-release-2-access-and-sharing.md) and [0042](0042-owners-only-by-handover-with-confirmed-email.md)

## Decision

1. **Several Admins** already work: the owner gives Admin to as many people as they like on Access (24-hour wait, owner emailed). Nothing changes there.
2. **Co-owners come in through the handover screen.** Admin, Owner gets a third choice, "Stay on as Owner (add a co-owner)". Same safeguards as a handover (0042): authenticator codes on both sides, both emails confirmed, 7 days to accept, emails at every step, audited. The wait after acceptance is **24 hours** (a full handover keeps 72). The new co-owner's earlier role ends when they become Owner (one role per person, 0048).
3. **Removing an owner or stepping down.** Any owner starts it with an authenticator code; it takes effect after **24 hours**. The person leaving either stays on as Admin or leaves. Any other owner, or whoever started it, can cancel; an owner being removed by someone else can't. Every owner, the alert address and the person leaving are emailed at the start and at the end.
4. **At least one owner always.** A removal can't start, and doesn't take effect, unless another owner would remain (counting removals already waiting). Owner grants are never ended on the Access screen any more; this 24-hour path is the only way out.
5. **An Admin can step down** from Admin at once, as long as another Admin remains. The owners are emailed.
6. **Owners are equal in the app.** Any owner can cancel an open handover. Owner alerts go to the alert address and, when there are several owners, to each owner's confirmed email.
7. **Hosting stays with the original owner.** Co-ownership is inside the app only: canister controllers, the offline backup identity and cycles move only by the hosting runbook (as 0038).

## Why

The owner wants partners to co-own a business and anyone to be able to give up a role, without opening a way to lose or hijack it. One way in (the handover) keeps 0042's protection; the 24-hour wait with any other owner able to cancel gives partners time to react, and the removed owner can't block it, so a partner who leaves the business can still be taken off.

## Rejected alternatives

- Owners can only step down themselves: safest against a hostile co-owner, but a departed partner can't be removed.
- Removing an owner needs every other owner: slow, and one absent owner blocks it.
- 72 hours for co-owner changes, like a handover: the owner chose 24.

## Consequences

- Code: `handover` (keep as Owner, 24-hour wait, any owner cancels, every owner emailed), new `owners` module (overview, removal, step-down, hourly `run_due`), `access::revoke` refuses Owner grants, `email::notify_owner` reaches every owner. Migration 87 widens `ownership_handover.keep_as` and adds `owner_removal`.
- Candid: new methods `offer_co_ownership`, `owners_overview`, `start_owner_removal`, `cancel_owner_removal`, `step_down_admin`; `HandoverView` gains `co_owner : opt bool`. `HandoverKeepAs` is unchanged (a co-owner offer reports `Admin` with `co_owner = true`), so there is no Candid break.
- The "at least one Admin" rule applies to stepping down only; the owner can still remove the last Admin on Access.
- A full handover now also ends the new owner's earlier role (0048), which it didn't before.
