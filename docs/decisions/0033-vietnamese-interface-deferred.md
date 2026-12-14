# 0033. Vietnamese interface deferred to the final product

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project thread ("Translate to vietnamese can be pushed back for final product") and on the #269 decision card

## Decision

Release 3 (Vietnamese interface, epic #13) pauses at what is merged and resumes as part of the final product, after the remaining feature work.

| Part | State |
|---|---|
| Catalog, language switch, glossary (#270) | Kept, merged |
| Screens moved to the catalog (#271) | Kept for every screen merged; the Payroll screen waits |
| Books screens (#272), emails in each person's language (#274) | Paused |
| Automatic translation Action (#273) | Paused. When it resumes, the owner's answer to #269 Q1 stands: a Claude key with a $10 monthly spend cap, created by the owner and added as the repo secret `ANTHROPIC_TRANSLATE_KEY` |
| #269 Q2 to Q5 | Defaults stand: glossary reviewed by the owner, Vietnamese date order with US money and numbers, staff screens and emails only, paper check for cash-only people |

New screens keep using the catalog: their English goes in `en.json`. Adding Vietnamese for them is optional until Release 3 resumes; a missing Vietnamese string shows in English.

## Why

The owner wants the remaining business features first. The catalog is already in, so nothing built now needs redoing later.

## Rejected alternatives

- Finish Release 3 now: delays features the owner wants sooner.
- Remove the catalog: throws away merged work and makes the later translation larger.

## Consequences

- No Claude key or monthly spend for translation until Release 3 resumes.
- The i18n test still fails on keys missing from or unused in `en.json`; it does not require a Vietnamese string for every key.
- Issues #271 (Payroll screen), #272, #273 and #274 are labeled `blocked` with a link to this record.
