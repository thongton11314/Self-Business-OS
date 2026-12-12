# Outcalls and chunked imports: spike notes

Issue #41 (pre-production review S6 and S7). Written 2026-12-12. Code: `canisters/organization/src/outcall.rs` (calls), `canisters/organization/src/probe.rs` (staging measurement), `canisters/organization/core/src/sync.rs` (sync skeleton), `frontend/src/imports/batch.ts` (file import).

## How outcalls are made

| Topic | Choice | Why |
|---|---|---|
| Pricing | Pricing version 2 for every call (`ic-cdk-management-canister` `HttpRequest`, which always sets it). The reservation is sized from the expected round trip and response size, and the unused part is refunded | Version 1 charges for `max_response_bytes` whether used or not and is deprecated |
| Mode per integration | **Non-replicated**: Resend (POST, sent once, with an idempotency key), Anthropic (answers differ every call), any other POST. **Replicated with a transform**: SimpleFIN, Plaid and Square reads, which become ledger entries | A replicated POST would send the email 7 times and hit rate limits 7 times. A non-replicated answer comes from one node that could change it, so it never feeds the books |
| Transform | `outcall_transform` (hidden from Candid) keeps the status and body and drops the headers. Integrations whose bodies carry per-request values (timestamps, request ids) add a field filter in their own PR | Each node's headers differ (dates, request ids); consensus needs identical responses |
| Size cap | Every call sets `max_response_bytes` (at most 256 KiB in code); a bigger reply is refused before it costs more; replies are checked again in `to_response` | Delivery is charged per response byte on every node, so big answers are the main cost |
| Errors | Plain text for status cards, never containing request headers (which hold keys) | 0003 #15: keys are write-only |

## Cost and round trip

Our subnet has 7 nodes. Version 2 charges a base fee (times n), a usage fee per node that makes the call (all n when replicated, one when not) and a delivery fee per response byte (n × (10n + 600) per byte). 1 trillion cycles is about $1.37 ([cycle costs](https://docs.internetcomputer.org/references/cycle-costs/)).

### Estimated from the formula (7 nodes)

| Call | Mode | Request bytes | Response bytes | Estimate (cycles) | About |
|---|---|---|---|---|---|
| Square sandbox GET `/v2/locations` (401) | Replicated | ~90 | ~160 | ~16M | $0.00002 |
| Resend POST `/emails` (401) | Non-replicated | ~60 | ~70 | ~13M | $0.000018 |
| Bank page, 20 KB after the transform | Replicated | ~150 | 20,000 | ~115M | $0.00016 |

These estimates turned out low for replicated calls (see the measured table). **The mode is chosen for correctness (send once, trust), not cost.** For reads, response size dominates: the delivery fee is about 4,700 cycles per byte here, so transforms should drop fields we don't store.

### Measured on staging

The staging organization canister runs `probe.rs` a few seconds after each deploy: three rounds of the two 401 calls above, keyless. Results stay in `health` until the next upgrade. Read them with `icp canister call 7kv52-7iaaa-aaaay-aafqq-cai health '()' --query -n ic` (field `probe`). Cycles charged is the balance drop around the call (includes a little noise from other charges); round trip is block time, so it moves in steps of about one round.

| Call | Mode | Cycles attached | Cycles charged | Round trip |
|---|---|---|---|---|
| Square sandbox GET `/v2/locations` (161 B reply) | Replicated | 62.4M | 34.8M, 38.9M, 39.4M (about 38M, $0.00005) | 2.9 s, 3.3 s, 4.2 s |
| Resend POST `/emails` (71 B reply) | Non-replicated | 39.7M | 9.2M, 9.3M, 21.7M (about 9.3M, $0.000013; the 21.7M sample includes other charges) | 2.1 s, 2.1 s, 2.5 s |

Measured 2026-12-12 on staging after the deploy of PR 114 (3 rounds). Findings:

- **Non-replicated is about 4 times cheaper** for small calls here (9M against 38M cycles), more than the formula estimate above suggested; the usage and delivery parts on every node weigh more than the base fee.
- Replicated calls take about 3 to 4 seconds and non-replicated about 2 seconds, so a person waiting on Test connection sees a short spinner; sync timers don't care.
- The reservation (cycles attached) is 1.6 to 4 times the charge; the rest is refunded, so the canister needs that much headroom per call in flight.
- The mode is still chosen for correctness first (send once; trust only consensus for the books); the cost difference makes the choice easier, not different.

### Monthly outlook at Release 1 volumes

| Use | Volume | Cycles a month | About |
|---|---|---|---|
| Email (Resend) | 3,000 (free tier), measured 9.3M each | ~28B | $0.04 |
| Bank feeds | 10 accounts every 4 hours, 20 KB pages (measured 38M plus ~94M delivery) | ~240B | $0.33 |
| Square | 10 locations every hour, 20 KB pages | ~950B | $1.30 |

Square at hourly polling is the biggest line; poll less often outside opening hours, and keep pages small.

## Sync skeleton

`bos_core::sync`: one row per feed (`sync_feed`) with the cursor, a lease and totals; `sync_seen` holds every stored item by the provider's id with a digest of its content.

1. A timer calls `begin(feed)`: takes a 10-minute lease and returns the saved cursor (or nothing if another run holds the lease).
2. The canister fetches one page from that cursor (an outcall, so the reply arrives in a later message).
3. `apply(lease, page, store)` stores new and changed items and moves the cursor in one transaction. Replayed items are skipped; edited items are passed on as changes.
4. On a failed fetch or store, `fail(lease, error)` releases the lease and keeps the cursor and the error for the status card.

A run that dies without `fail` (trap, upgrade) holds the lease until it expires; its late `apply` is refused because the lease changed. Tests: `sync::tests` (interrupted mid-page, dead runs, replays and edits).

## Chunked imports

Files are parsed in the browser (`parseCsv`: quotes, embedded commas and line breaks, CRLF, byte-order mark) and split by `toBatches` into batches under 960 KiB of JSON, in order, each with an index. ICP limits an ingress message to 2 MiB; staying under 1 MiB leaves room for Candid and headers. The canister stores each batch in one transaction and records the last batch index, so an import resumes where it stopped. The canister method arrives with the first import feature (bank file import).

## Still open

- Square Orders may need OAuth rather than a personal access token (integrations.md); check when Square is built.
