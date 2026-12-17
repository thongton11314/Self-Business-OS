# 0096. Flexible license types

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project chat: "Go ahead", answering the summary that said "All recommended" works for the 7 questions in [#707](https://github.com/thongton11314/Self-Business-OS/issues/707). Every recommended option is taken: boards approved as drawn (Q1), "Something else" for HR, the owner and staff with HR review (Q2), "any one of" (Q3), reminder days per type (Q4), the business as a holder (Q5), no custom fields (Q6), start from a list (Q7). Task [#706](https://github.com/thongton11314/Self-Business-OS/issues/706)
- Asked for: 2026-12-17 by the owner, in the project chat: "License type should be flexible to add or update; think about case that there are multiple license that we can't keep track off."
- Amends [0075](0075-joining-and-leaving-progress.md) (board 94, licenses #587)

## Decision (boards 138 to 140)

1. **License types are managed on their own tab** of People › Licenses: grouped, searchable, filtered by group, holder and archived. HR and the owner (`people.manage`) add, edit, rename, merge, archive and restore them at any time. Delete only when nothing uses a type.
2. **Each type carries its own settings:** group (free text with suggestions), usual issuer, short name for the schedule, holder (a person, each place, or the business), whether it runs out and how long it's usually good for (suggests the next expiry), reminder days (up to 4, default 60, 30 and 7), a renewal note shown in each reminder, and whether to ask for a card photo (optional or required) and an issue date. The holder can't change once licenses are on file; make a new type and merge.
3. **Required for, with "any one of".** A job title or place can require a type, or any one of several types (a nail technician holds a Manicurist or an Operator license). Missing, the joining step and the schedule warning all read it.
4. **"Something else."** When adding a license, HR and staff (on Me) can type a name that isn't a type yet. It makes a type marked New to review, with default settings, that counts, shows and reminds at once. Only HR or the owner keeps, renames or folds it into another type. A staff member's license still waits for HR's check, as today.
5. **Merge.** Folding one type into another moves its licenses (numbers, dates, photos, checks) and requirements, archives the old type with a note of where they went, and is audited. Both must have the same holder.
6. **Start from a list.** A company with few types is offered common ones for its kind of business (nail salon in Texas first); each ticked one becomes an ordinary type.
7. **The licenses list scales:** filters by group, type, place and status, and a view grouped by type with counts on file, running out, expired and missing. CSV export keeps the filters and the last-4 rule.

Unchanged: only the last 4 characters of a number are kept; an expired license warns when scheduling and never blocks clock-in (0075); who reads and checks licenses.

## Why

A salon keeps more licenses than the first version assumed: each worker's state license, each place's permits, the business's tax permit and insurance, and things like CPR cards that only some people hold. When the type isn't set up, nothing can be recorded and it is forgotten. Letting anyone record "something else" and tidying the list afterwards keeps every license on file; per-type reminders and notes fit licenses that renew yearly or need classes first.

## Rejected alternatives

- Custom fields per type (Q6 option B): more to build and more places for personal data; a renewal note and an issue date cover the need.
- Only HR can add a license of a new kind: the person holding it often knows first.
- Fixed reminders for every type: a yearly health permit and a 2-year state license need different lead times.

## Consequences

- Migration with additions only; existing types keep today's behaviour. Candid additions only.
- Screens: tabs on `/people/licenses`, a type editor, "Something else" on Add a license and on Me. Boards 138 to 140 in [design/license-types-2026-12-17](../design/license-types-2026-12-17.md).
- The Ask licenses tool gains the same filters (0037).
- Production gets this only with a deploy the owner approves.
