# 0089. No pay amount in offer letters

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project chat ("No need to show pay amount"), answering [#636](https://github.com/thongton11314/Self-Business-OS/issues/636)

## Decision

The offer letter a new hire signs (#588) is filled from their approved hire with name, company, place, title, start date, pay type and manager, and never with the pay amount. There is no `{pay}` placeholder.

## Why

Pay rates are sealed in the browser to the company's HR key ([0003](0003-security-by-design.md) #12; [0034](0034-pay-figures-readable.md) keeps rates sealed); the canister can't read them, so it can't put them into a document it stores and fingerprints in the clear. The hire learns their rate from HR and sees it in their own private details.

## Rejected alternatives

- Fill the amount in HR's browser and seal the signed letter: keeps privacy but makes the signed copy unreadable to anyone without the key, and the fingerprinted text would no longer be what the canister checks.
- Store the amount in the clear for offers only: breaks 0003 #12.

## Consequences

`bos_core::hr_docs::fill_offer` stays without an amount; see [hiring-notes.md](../design/hiring-notes.md#documents-signed-on-the-phone-588).
