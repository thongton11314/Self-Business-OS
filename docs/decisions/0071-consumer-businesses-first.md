# 0071. Design for consumer businesses first

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project chat ("This application is for B2C mainly so let streamline for the design. For example, sales, salon, nails, bar, etc..")

## Decision

Business OS is designed first for businesses that sell to consumers: retail shops, salons, nail bars and bars. Screens, menus and defaults put the daily work of those businesses first:

- walk-in sales and the day's takings, cash drawers and tips,
- customers (visits, rewards, win-back) and booking,
- staff, shifts, time and payroll,
- bills, bank and the books in the background, for the owner and the accountant.

Business-to-business features stay available but out of the main path: invoices to business clients, client job sites, hourly billing and statements to customers sit last in their group, or behind a setting, and never on a phone bar or Home by default.

## Why

The owner's businesses, and the ones the app is for, sell to walk-in consumers. A menu or Home that leads with invoices and clients reads like accounting software for agencies and buries what a salon or bar does every day.

## Rejected alternatives

- Equal weight for B2B and B2C: keeps invoices and client billing in the main path for businesses that rarely use them.
- Remove the B2B features: some owners still invoice a corporate client or an event, and the books need them.

## Consequences

- The regrouped menu ([0067](0067-left-menu-grouped-by-the-work.md), #532) orders Sales as Today, Customers, Booking (Release 2), then Invoices last.
- New screens and reviews check against this record: Home, phone bars and setup lead with sales, customers, staff and cash.
- Hiding Invoices entirely for businesses that never invoice (a setting) changes approved board 60, so it goes to the owner as a decision issue before it is built.
