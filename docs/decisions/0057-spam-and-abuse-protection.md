# 0057. Spam and abuse protection: per-person limits, closed open doors, no double saves

- Status: Accepted
- Approved: 2026-12-15 by the owner, in the project thread "Protect against button spam and abuse" ("Go ahead all with your recommendation so far, keep building"), after the spam and abuse audit

## Decision

Four fixes, one issue and pull request each:

| # | Fix | Issue |
|---|---|---|
| 1 | Every person's updates are counted: 60 a minute and 3,000 a UTC day. Just past a limit the call is refused inside the canister with a readable message; well past it (twice the minute limit, or the day limit) `inspect_message` drops the caller's calls for free. Controllers, the files canister, timers and query calls aren't counted. Controllers can change the limits (`set_call_limits`); an upgrade puts back the defaults | #453 |
| 2 | The calls anyone can make without signing in cost almost nothing and can't block real people: the email-sharing sign-in start needs no management-canister randomness and keeps no list a flood can fill; unknown invoice-link codes and `health` updates from non-controllers are dropped by `inspect_message`; query methods called as updates are dropped | #454 |
| 3 | Every save button locks while it saves (bill payment didn't), with a test that catches a screen that forgets | #455 |
| 4 | Money saves (payments, bills, claims, journals, cash paid-outs) take an optional request key; the same key within 24 hours returns the first result instead of saving again | #456 |

## Why

ICP charges the app, not the caller, for every update. The audit found the costly actions already limited (uploads, storage quotas, private keys, Ask, wrong codes) and strangers dropped for free, but nothing limited how often a person with access, or a stolen session, could fire cheap updates; three calls were open to anyone; one money button could be double-tapped; and a retry after a dropped connection could save twice. 0003 #18 promised per-user limits.

## Rejected alternatives

- Limits only in `inspect_message`: it runs on one node, can't keep counts and isn't a security check, so the real check is inside the call.
- Refusing in `inspect_message` as soon as the limit is hit: the person would see an unreadable reject instead of "wait a minute".
- Counts in the database: a write on every read-only update; heap counts that reset on upgrade are enough.

## Consequences

- Tests that make many calls at one PocketIC time raise the limits (`integration_tests::relax_call_limits`); `tests/call_limits.rs` tests the real ones. The staging scenario runner raises them the same way if it needs to.
- New update methods get the limit through the guard wrappers; nothing to add per method.
- This is how the design doc's threat 9 (cycle-drain spam: per-user rate limits) is met.
