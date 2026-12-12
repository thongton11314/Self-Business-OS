# 0001. Build on the ICP confidential subnet in Rust

- Status: Accepted (files canister per organization: [0017](0017-pre-production-review-answers.md))
- Approved: 2026-12-11 by the owner (platform decision in the redesign thread; see [design doc](../design/business-os-design.md#key-design-decisions))

## Decision

Business OS is a new build, not a port of the earlier version. It runs entirely on the Internet Computer, on the public confidential (AMD SEV-SNP) subnet `re2t4`, so node operators can't read the books.

| Topic | Chosen | Rejected | Why |
|---|---|---|---|
| Platform | ICP confidential subnet | Regular cloud with PostgreSQL | Owner requirement: on-chain hosting with data node operators can't read |
| Language | Rust canisters, TypeScript web app | Motoko | Mature libraries (SQLite, crypto), strong typing for money |
| Tenancy | One canister per organization | One shared canister | Hard isolation, independent upgrades, separate storage limits |
| Storage | SQLite inside the canister | Key-value stable structures only | Accounting needs joins, indexes and transactions |
| Location books | One ledger per legal entity, every line tagged with its unit | A ledger per location | Company and location statements can't disagree |
| Access | One grant model with operate and oversee modes | Roles plus feature flags | One rule to reason about and test |
| Sign-in | Internet Identity 2.0 (Google, Apple, Microsoft or passkey) | App-run passwords | No password database; staff need no ICP knowledge |
| Reports | Running balances updated at posting | Summing journals per request | Stays under ICP's per-call compute limit |
| Bank data | Provider feeds (SimpleFIN, Plaid) plus CSV fallback | CSV only | Less manual work, same review step |
| Web app | React and Vite as static files | Next.js with a server | ICP serves static files; no Node server |
| Translation | English in code; Vietnamese later via a GitHub Action that calls Claude and caches strings | Run-time translation | No per-visit translation cost |

## Scope

US-only business: USD, US banks, US payroll through a provider. Vietnamese is a UI language only, added after features are done. Built for many organizations (one canister each), running only the owner's for now.

## Consequences

- Reporting and imports must respect ICP limits (40B instructions per update, 2 MiB messages): chunk large work, keep running balances.
- Tenant isolation is per canister, enforced in code, not by a database.
- Sensitive fields use vetKeys encryption (see [0003](0003-security-by-design.md)).
