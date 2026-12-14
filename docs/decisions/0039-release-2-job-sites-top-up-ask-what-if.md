# 0039. Release 2 job sites, cycle top-up and Ask what-if: mockups 40 to 42

- Status: Accepted
- Approved: 2026-12-14 by the owner, on the decision card in the project thread ("Approve all as drawn"), recorded in [#329](https://github.com/thongton11314/Self-Business-OS/issues/329)

## Decision

Mockup boards 40 to 42 on the [Release 2 job sites, cycle top-up and Ask what-if canvas](https://claude.ai/artifact/Fy5oXcefvAhA2FKr1V59cU) are the design for this work, as drawn:

| Board | Feature | Rules |
|---|---|---|
| 40 | Client job sites on the locations map (#330) | A job site is an address on a client's record; a client can have several. Seen by whoever reads the client's books or its time; changed by whoever may change the client. Pins come from the address search (Google, when Google maps is on) or a point placed by hand. No one's live location is ever stored. Chips: our locations, client job sites, scheduled this week. |
| 41 | Automatic cycle top-up (#331) | Built as drawn and shipped switched off. The app's own top-up account is funded only by the owner; when days left fall below the owner's threshold, it turns ICP into cycles for this app only, never past the owner's per-top-up amount or monthly limit. Turning it on or changing limits needs the owner's passkey and is audited; every top-up, skip or failure emails the owner. Claude never funds the account, turns it on or tops up. |
| 42 | Ask drafts a what-if scenario (#332) | Ask fills the What-if form (#314) and runs the numbers without saving; saving is a button the person presses and needs the What-if right. Ask never saves, starts a budget or changes the books (decisions 0015, 0016). |

Question 3 of #329 (placing addresses with Google's geocoder) took its default: the same as locations, Google with a manual pin when Google is off.

## Why

The design doc lists client job sites on the map and automatic top-up of cycles from an ICP balance for Release 2, and Ask drafting what-if scenarios once they ship (decision 0016). The top-up spends ICP, so it needed the owner's explicit yes; the most it can ever spend is the owner's monthly limit, from an account only the owner fills.

## Rejected alternatives

- Top-up by hand only (alerts and a guide): the app could stop if an alert is missed.
- Live staff location for job sites: out until a privacy review (design doc, Later).

## Consequences

- #330, #331 and #332 may start; #332 also waits on #314.
- Every feature follows decision 0037 (reachable by Ask, easy to navigate).
