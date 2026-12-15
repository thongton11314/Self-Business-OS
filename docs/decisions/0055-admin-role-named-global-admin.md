# 0055. The Admin role is called Global Admin

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread ("Admin name seem not the good name, maybe Global Admin sound good?"); issue #447

## Decision

People see the top role as **Global Admin** (Vietnamese: **Quản trị viên toàn cầu**) on every screen, email, invite and message. The internal id stays `Admin` in Candid and `admin` in the database, so nothing stored or called changes. The **Admin** menu area (Access, Roles, Integrations, Operations...) keeps its name.

## Why

Since [0051](0051-admins-above-owners-for-access-and-setup.md) the Admin role sits above Owner. "Admin" read like a junior IT helper and clashed with the Admin menu area; "Global Admin" says it covers the whole organization.

## Rejected alternatives

- Renaming the internal id: a Candid break and a data migration for a label change.
- Renaming the Admin menu area too: the owner asked only about the role's name.

## Consequences

- `invitations::role_label`, `mail_text` `role.Admin`, and the `role.Admin` i18n strings carry the name; messages that name the role say "Global Admin".
- A custom role can't be named "Admin" or "Global Admin".
- Bulk invite rows still match the role by "admin" or "global admin", and both are refused.
