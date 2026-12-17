# Flexible license types, 2026-12-17

The owner asked: "License type should be flexible to add or update; think about case that there are multiple license that we can't keep track off." Approved the same day with every recommended answer: [decision 0096](../decisions/0096-flexible-license-types.md), questions in [#707](https://github.com/thongton11314/Self-Business-OS/issues/707), task [#706](https://github.com/thongton11314/Self-Business-OS/issues/706). Checked on `main` at `0744da6`.

## Today on main (#587, board 94)

- **Types can be added but not changed in the app.** People › Licenses has a small "License types" form that only adds (`save_type` in `canisters/organization/core/src/licenses.rs` can also rename and archive, but no screen calls it that way). There is no edit, archive, restore or merge on screen.
- **A type has only a name and "held by a place".** Everything else is the same for every type: reminders always at 60, 30 and 7 days; issuer, number (last 4), expiry and photo always asked; no group, no usual length, no note.
- **Holders are a person or a place.** A business-wide permit (sales tax permit, insurance) has to be filed against the legal entity as if it were a place.
- **Every required type is required.** A job title that requires Manicurist and Operator needs both; board 94's "Manicurist or Operator" can't be set up.
- **Staff pick only from existing types** on Me, and HR only from the list. A license nobody set up yet can't be recorded at all, which is the "can't keep track of" case.
- **One flat list** sorted by soonest expiry: no filter by type, group or status, no counts per type.

## Mockups

| Board | What |
|---|---|
| [138](license-types-2026-12-17/138-license-types.jpg) | People › Licenses › License types: groups, search and filters, held by a person, each place or the business, required for, expiry, reminders and how many are on file; New to review; Edit, Merge, Archive and Restore |
| [139](license-types-2026-12-17/139-edit-a-type.jpg) | Edit a type: group, usual issuer, short name, holder, runs out or not, usually good for, reminder days per type, a renewal note, what to ask for, required for with "any one of"; merge, archive, start from a list |
| [140](license-types-2026-12-17/140-something-else.jpg) | "Something else" when adding a license (HR on a computer, staff on Me on a phone) makes a type in New to review; the licenses list with filters and a view grouped by type |

Boards 138 to 140 follow 137 (add-owner thread). Names and the business are made up; the Texas details (TDLR, renewal every 2 years, 4 hours of classes) are examples the owner edits, from [TDLR's 2025 CE notice](https://www.tdlr.texas.gov/news/2025/06/16/new-continuing-education-requirements-effective-september-1-2025).

## Likely build (after approval)

- Migration: `license_type` gains `grp`, `issuer`, `short_name`, `holder` (person, place, business), `expires` (0/1), `valid_months`, `remind_days` (up to 4), `renew_note`, `ask_photo`, `photo_required`, `ask_issued_on`, `review` (new from "Something else"), `merged_into`; `license_requirement` gains `any_of` (a group number per title); `license` gains `issued_on`. Additions only; existing rows keep today's behaviour (60, 30, 7; person or place; each required).
- Core: one guarded `licenses::save_type`, `merge_types`, `review_type`; "missing" and the schedule warning read any-of groups; the hourly run reads each type's days. Candid additions only.
- Screens: tabs Licenses, License types, New to review on `/people/licenses`; the type editor; "Something else" in Add a license and on Me; filters and group-by-type on the list.
- Ask: the licenses Ask tool gains type, group and status filters from the same core function (0037).
