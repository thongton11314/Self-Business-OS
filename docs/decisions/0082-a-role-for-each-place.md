# 0082. A role for each place: person + role + place, roles add up

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the role-for-each-place mockups, boards 115 to 120?", option "Approve as drawn", which takes every pick shown on the boards), recorded in [#630](https://github.com/thongton11314/Self-Business-OS/issues/630)
- Supersedes [0048](0048-one-role-per-person.md)
- Point 4 amended by [0088](0088-global-admin-is-the-top-role.md): Owner and Global Admin may be held together

## Decision

Access works like Azure role assignments: a role is given to a person at a place, and what they can do is all their roles added together.

1. **An assignment is person + role + place.** The place is the whole business, a company or a location. A role at a company covers all its locations; a role for the whole business covers everything (as the guard already does).
2. **Different roles at different places are allowed.** Someone can be Location manager at Lotus Petal Frisco and Staff at Golden Crumb Deep Ellum, with one sign-in. At each place they can do what their roles covering that place allow, never more. Nobody switches roles.
3. **One role per person at each place.** A second role at the same place is refused; the role there is changed with **Change role**, which now works per place (0048's rules for it otherwise stay: the new grant starts as the old one ends, waits where the role waits, audited, emailed).
4. **Owner, Global Admin and CPA are a person's only role.** They can't be given next to another role, and nobody holding one gets another. Global Admin and Owner still arrive only by Change role or the handover (0042, 0050), which end the person's other roles when they start.
5. **HR may give Staff when adding a job**, only at places where they hold HR. A stronger role becomes a task for the owner and Global Admins. Otherwise who may give what is unchanged (owner and Global Admin any allowed role, a location manager Staff at their own location, HR moves the same role per 0072).
6. **An invite to someone already on the team** for a different place and an allowed role adds that role instead of being refused. It is still refused for the same place and for Owner, Global Admin or CPA holders.
7. **Screens** (boards 115 to 120 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt)): Settings › Access lists one line per role and place, by person or by place, and the "More than one role" list is replaced by a flag for same-place or Owner/Admin/CPA stacking; Give a role previews what the person can do at each place; a person's page shows each job's role and company-wide roles apart; Home, phone and Ask tag each item with its place and show manager work only where the person manages.
8. Unchanged: people aren't shared between tenants (a new tenant invites its staff again); nobody approves their own items anywhere; nobody changes their own roles; sign-in length and authenticator codes follow the person's strictest role; 24-hour waits and owner emails.

## Why

The owner asked whether one employee can work at several places and companies. Jobs already allowed that, but 0048 gave a person one role everywhere, so a manager at one place couldn't be Staff at another. Asked how Azure and AWS handle it, the owner chose the Azure model: assignments per scope that add up, with no switching. The guard already checks every grant by its own role and place, so this lifts a rule rather than building a new engine. Rule 4 keeps 0048's reason (no Staff role stacked on the owner, separation of duties from 0030).

## Rejected alternatives

- AWS-style switching (pick the role you work as after sign-in): suits engineers, confuses staff on a phone.
- Let anyone mix roles, Owner and Global Admin included: adds nothing, since those roles cover everything, and blurs who did what.
- HR asks the owner each time a job needs Staff access: safer on paper, one more step for the owner on every hire at a second place.
- Keep one role per person with the workaround (manager limited to one place, other job without access): works but leaves the person without Staff features at the second place.

## Consequences

- Build: [#631](https://github.com/thongton11314/Self-Business-OS/issues/631) (rules, Access, Give a role, Change role per place), [#632](https://github.com/thongton11314/Self-Business-OS/issues/632) (person page and Add a job), [#633](https://github.com/thongton11314/Self-Business-OS/issues/633) (Home, phone and Ask tags). Until #631 ships, 0048's behavior stays in the code.
- Code: `invitations::redeem` and `let_in` keep `ON_TEAM` only for the same place and for Owner, Admin and CPA; `access::grant` gains the one-per-place and only-role checks; `access::change_role` takes a place.
- Notes: [access-model-notes.md](../design/access-model-notes.md) gets the rules when #631 lands.
