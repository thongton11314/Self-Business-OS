# 0030. Admin-adjustable roles with protected defaults, right after Release 1

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the project thread (decision card, option "Right after Release 1"), answering [#241](https://github.com/thongton11314/Self-Business-OS/issues/241) and the role-matrix walkthrough on #48. The permission split in rules 1 to 5 was confirmed by Claude on the owner's delegation in the project thread (2026-12-13 20:31Z, "You have my permission to self decision")

## Decision

Admins will be able to adjust role permissions later, while protected defaults stay. Release 1 goes live on today's fixed, tested matrix. Adjustable roles are the first item of the next release ([#242](https://github.com/thongton11314/Self-Business-OS/issues/242)).

The design proposed in #241:

1. The 8 built-in roles are protected defaults, each with "Reset to default".
2. Admins switch everyday permissions on or off for any role except Owner and Admin, and create custom roles from a built-in one. Everyday permissions are time, reports read, sales read and import, customers, people read and staffing, file sharing, and cash drawer operate.
3. Only the owner changes money and private permissions: books, bank, bill and claim approval, cash review, periods, HR private details, audit, granting access and integrations. Each change waits 24 hours and emails the owner.
4. Some things are locked for everyone: the Owner role and owner-only powers, separation of duties and the 24-hour waits, no approval permission for Staff, and approval amounts staying on the Limits screen.
5. Every change is audited with before and after, and raises the security alert.

Rules 1 to 5 were the recommendation shown to the owner, and they are confirmed as written. Production deploys, keys and spending still need the owner every time; this delegation doesn't cover them.

## Why

The owner wants flexibility without losing safe defaults. Changing who can touch money is the riskiest part of the app, so the flexibility goes on top of defaults that are already tested.

## Rejected alternatives

- Inside Release 1: would delay go-live about a week, and would add risk to the central guard just before real data.
- Fixed roles only, with code changes on request: not what the owner asked for.

## Consequences

- `matrix.rs` stays the source of the defaults; the new work adds stored overrides and a test for every locked rule.
- The Roles screen is mockup board 24, approved by the owner on 2026-12-13 (decision card in the project thread).
- #48's walkthrough confirmed today's defaults for go-live (2026-12-13), and #48 is closed.
