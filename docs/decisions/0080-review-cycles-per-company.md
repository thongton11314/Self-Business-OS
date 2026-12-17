# 0080. Review cycles run per company

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread on testing the staff side on staging ("Go ahead" to the coordinator's recommendation that a cycle can be started for one company, and "Go ahead" to one review per company for people who work at several). Tracked in #618.

## Decision

1. Starting a review cycle names one company. Only people with a job at that company during the period get a review and its tasks; the reviewer is their manager there (their job's manager, else a location manager at their place there, else an owner).
2. Someone who works at two companies gets a separate review from each company's cycle, each with that company's reviewer. Their reviews show together under Reviews › My reviews. Each company's team view shows only its own reviews (as today: `people.read` at the person's place; text sealed to that company's HR key).
3. The cycle list shows each person only cycles for companies where they hold a role.
4. People › Reviews › Start a cycle always sends a company (the first one picked). The canister still accepts an input without one from older clients and covers every company the starter manages, with one review per person, as before.

## Why

The owner wanted to test reviews at a test company on staging without opening reviews at their real company, and asked how people with jobs at several companies are handled. One person record carries jobs at several companies, but a cycle holds one review per person, so a cycle per company gives each company its own review without a schema change.

## Rejected alternatives

- One cycle for all companies with a review per person per company: needs the `UNIQUE (cycle_id, person_id)` rule changed (a table rebuild migration) and mixes companies in one team view.
- Choosing places inside a company: not asked for; a company is the unit with its own HR key and books.

## Consequences

- `PerfCycleInput` gains `company_id : opt nat64` (backward compatible). The audit entry `people.review_cycle` ends with the company id or `all`.
- The cycle list shows a person only the cycles with a review at a company where they hold a role (at, above or below it), and the ones they started, so one company's cycle names stay out of sight at another.
- Code: `perf_reviews::start_cycle`, `frontend/src/people/PerfReviews.tsx`.
