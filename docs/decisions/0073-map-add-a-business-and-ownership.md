# 0073. Add a business on the map in two clicks; owners confirm it's theirs

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd9EEcZ8mwy6jaoL5nGojKAV): "Confirm and record (free)" on the ownership card; "Sound good" on mockup boards 60 and 60b; "Go ahead all" on board 60c, the hover card. Mockups: [Business OS map: add a business in two clicks](https://claude.ai/artifact/GwF76qcfcAb2yu8GjWb9Fq).

## Decision

| # | Question | Answer |
|---|---|---|
| 1 | How do we check that a business added on the map belongs to the owner? | **Confirm and record.** Only Owner and Admin (`ORG_MANAGE` on the place) can place a pin from Google. They tick "I own or run this business" on the confirm card, and the canister records `map.owner_confirmed` in the audit trail: who, when, which place, and a digest of Google's place id. No code by phone or email. |
| 2 | How does adding a place work? | **Search, pick, confirm** (board 60): one search box on top of the map (Places API (New)). Picking a result moves the map there. One card holds the name, street address and pin, plus the ownership tick. "Nothing found" offers three ways out: search the street address, drop the pin by hand, or add the place without a pin in Business setup. |
| 3 | Places with an address but no pin, and pins far from their address | A banner offers "Place all N" from the saved addresses (Google Geocoding, already on the key). A pin more than 1 mile (1,609 m) from its address is flagged, with "Move to the address". |
| 4 | Business setup (board 60b) | "Add a location" uses the same search and card. It creates the location with its name, address, pin and time zone in one step. Typing by hand still works for places not on Google. |
| 5 | Hover card (board 60c) | Ranked for a consumer business: today's sales against a usual day like it, who's on now against the schedule, what needs the owner at this place, and labor against sales. This month's margin stays one click away in the report. On phones, a tap shows the same card. |
| 6 | Who the search is for | The business's own storefronts and offices (B2C first). Client job sites are placed from their own list. |

## Why

Google and Yelp send a code to the listed phone, and Square checks the tax id against IRS records. Those prove ownership to a public directory. Business OS is one business per install ([0022](0022-one-business-per-install.md)), and the person adding places is already its Owner or Admin. So the real risk is picking the wrong place, which the confirm card and audit trail catch at no cost. Square, Gusto, Deputy and Homebase all treat a location's address as its pin, with no separate map step.

## Rejected alternatives

- Code by email to the website's domain: free, but fails for businesses on Gmail. Can be added later.
- Code by phone: needs a paid SMS service, which is new spending.
- No check: leaves no record of who said a place was theirs.

## Consequences

- New canister method `confirm_place_owner(node_id, google_place_id)` (audit only, no migration). Issue #544.
- Geocoding answers stay in memory only and are never stored on the device ([0027](0027-open-map-tiles-and-tab-data-copy.md)).
- The hover card's "today" figures come from a new read-only query `place_today(node_id)` (#549): sales so far against the average of the same weekday over the last 8 weeks (days with sales only), people clocked in against published shifts covering now, labor so far at the job titles' cost rates. Each part shows only where the viewer's grants reach it, and a part with no data is left out rather than shown as zero. "Open until 7 pm" on board 60c waits for store hours, which aren't stored yet.
