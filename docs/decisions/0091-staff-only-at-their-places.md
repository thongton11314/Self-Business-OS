# 0091. Staff see only their assigned places: Staff is given at a location or office

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project thread ("For another role except Global, and Admin, … they only see the assigned locations"; "Owner can set multiple company, location for each staff, hr, etc. … they see what they are assigned for"; decision card "What should happen to Staff already given for a whole company?", option "Keep them, list them to fix"), recorded in [#673](https://github.com/thongton11314/Self-Business-OS/issues/673)

## Decision

1. Everyone except Owner and Global Admin sees only the places their roles are given at (0082: a role at a company covers its locations). This was already how the guard works; tests now lock it in.
2. **Staff is given only at a location or an office** (head office or holding office), never for a company, region or the whole business. Give a role, Change role, invites and spreadsheet invites refuse it with "staff is given at a location or office", and their place lists offer only offices and locations for Staff. Custom roles built on Staff follow the same rule.
3. One person can hold roles at several places and companies (0082). Staff who work at three locations get Staff at each of the three.
4. Company roles (HR, Accountant, Finance controller, CPA) stay company-wide on purpose: their work covers the whole company.
5. Staff grants given for a company or more before this rule keep working. Settings › Access lists them under "Staff for more than one place" so the owner removes each line and gives Staff at the person's own place.

## Why

The owner asked that staff see only the locations they are assigned. The guard already scoped every list to a person's grants, but a single company-wide Staff grant showed every location under it. Location manager was already location-only; Staff was the gap.

## Rejected alternatives

- End company-wide Staff grants automatically: could lock real staff out on the next deploy without warning.
- Limit company roles (HR, Accountant) to locations too: their work is company-wide by design (0082).

## Consequences

- Code: `access::validate_grant` (Staff place check), `nav/roles` `fitsPlace`, `InvitationsPage` `placesFor`, `AdminPage` `staffAboveAPlace` flag.
- Notes: [access-model-notes.md](../design/access-model-notes.md) "Who grants what".
