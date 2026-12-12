# 0014. Customers are mostly people (B2C): point of sale, booking, rewards and privacy

- Status: Accepted
- Approved: 2026-12-12 by the owner, on decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd3tPvYTC1BSdZhS26jRmcrp) (owner access only), for issue #25. Supersedes the B2B customer parts of [0004](0004-functionality-and-releases.md) (module 7, clients and invoices) and the loyalty row of [0013](0013-owner-insights-and-growth.md).

## Decision

| Topic | Decision |
| --- | --- |
| Customers | Mostly people. A customer is a person with name, phone or email, home location, visit history and consent flags. Invoices stay for the occasional business customer. |
| Payments | Checkout runs on **Square**. Business OS reads sales, refunds, tips and card fees through Square's API (read-only, like bank feeds), posts them to the books per location each day, and matches the deposit in the bank inbox. Business OS never takes or moves money. |
| Point-of-sale choice | Each location has one point-of-sale connection, picked by the admin. Release 1: Square direct, plus a file import (CSV or Excel with saved column mapping) for any other point of sale. Direct connectors for Stripe, Clover, Toast or others are added later, only when a location uses one. Switching providers changes the connection, not the screens. |
| Booking | Built into Business OS, Release 2: calendar per location and staff member, public booking link, reminders with consent. Checkout stays on the point of sale. |
| Loyalty | Built into Business OS: visit or spend rewards, prepaid packages (unused balances owed in the books), memberships and referral rewards. Each reward type is a program, so its cost and return show in Programs and ROI. Measures (repeat rate, visits per customer, average sale, lifetime value, at-risk customers, new versus returning) in Release 1; rewards, packages, memberships and retention by joining month in Release 2. |
| Privacy | Staff see first name, last initial and visit history. Full contact details are encrypted with vetKeys and visible only to managers and the owner, with each view logged. Marketing messages only with recorded consent. Export or delete a customer on request. |
| Release | Customer side (customer list, point-of-sale import, loyalty measures) in Release 1. |
| Later option | Our own checkout inside Business OS, using an interchange-plus processor's SDK and Tap to Pay on iPhone or Android (no extra hardware), plus pay by bank for memberships and packages. Not approved: it would make Business OS part of the payment flow (PCI scope, counter uptime) and change the "never moves money" rule, so it needs its own owner decision. Worth revisiting when card sales pass about $25k a month. |

## Why

The approved design assumed a few dozen business clients billed by invoice. The owner's customers are mostly people who pay at the time of service. Square gives staff a ready checkout on day one while Business OS stays read-only for money, keeping the approved security posture.

## Rejected alternatives

- Stripe Terminal with a checkout built in Business OS now: more to build and puts the app in the payment flow.
- Invoices only: doesn't fit people paying at the counter.
- Square Appointments and Square Loyalty: the owner chose booking and rewards built into Business OS, with no monthly add-on fees and rewards tied to ROI.
- Full customer details for all staff: weaker consumer privacy.

## Consequences

- Module 7 becomes "Customers and sales"; the client concentration insight is replaced by repeat rate and new versus returning customers.
- New Release 1 work: point-of-sale connections (Square, file import), daily sales posting and deposit matching, customer records with masked fields.
- New Release 2 work: booking, rewards, packages, memberships.
- Mockup boards 16 (customers and loyalty), 18 (sales) and 19 (booking), plus changes to owner home, digest, location drill-down, guided setup and invoice.
