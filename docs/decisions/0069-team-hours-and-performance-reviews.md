# 0069. Team hours for today, this week and the year, and performance reviews

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread ("Go for this" on the suggested metrics, then the decision card "Approve mockups 61 and 62 for team hours and reviews?", option "Approve, encrypt review text"), recorded on #534

## Decision

| Topic | Decision |
|---|---|
| Team hours | A Team hours tab under People › Time (mockup board 61). Today opens first, then This week. This year is for reviews. Per person: hours worked against scheduled, on-time rate, no-shows, overtime past 40 hours a week and time off, with flags for late, not in, near overtime and missed clock-outs. Place filter and an audited CSV export. One guarded read behind the tab, a widget and Ask (0037). Build issue #535 |
| Who sees team hours | The owner and Global Admin see every place. HR and location managers see their places (`time.read`). Staff see only their own numbers on Me |
| On time | Clocked in no more than 5 minutes after a published shift's start, with the grace period set per place. A published shift with no clock-in by its end is a no-show. People without a schedule aren't counted |
| Labor cost share | Shown only to the owner, Global Admin and finance roles; managers see hours only |
| Reviews | People › Reviews (mockup board 62). Cycles are yearly by default; the owner or HR can start quarterly or one-off cycles. Steps: self review, then the manager's review, then sign-off, then the person's reply and acknowledgement. Changes after sign-off need a reason and are audited. Build issue #536 |
| Rating | 4 areas (Reliability, Quality of work, Teamwork, Customer care) rated 1 to 5. The owner or HR can rename the areas or add up to 6. The overall rating is the average. No effort or activity scoring |
| Who reviews whom | The person's location manager. The owner reviews managers and people without a manager. Nobody reviews themselves. The person sees the review only after sign-off |
| Review privacy | Written text (self review, manager notes, goals, reply) is encrypted in the browser with the company's HR vetKey, like pay and home address (#78). Ratings stay readable so team and place averages work |
| Order | Team hours first, then reviews; both in the Release 2 milestone |

## Why

The owner asked to see all staff hours for today, this week and the year, and asked for individual and team performance reviews. Homebase and Deputy lead with scheduled against actual hours, overtime and attendance; punctuality reports turn lateness into an on-time rate; Lattice runs self review, manager review, then a meeting, in about two weeks. Business OS already has the clock, schedules (#461), timesheets and time off, so these need no new data entry. Review text is sensitive HR data, so it gets the same protection as pay.

## Rejected alternatives

- Plain review text, readable by anyone whose grants reach it and audited on view: simpler, but weaker than how pay is kept.
- Effort or activity scores: they measure the wrong thing for shift work and invite distrust.
- Peer and 360 reviews: too heavy for a team of about 23; can come later.

## Consequences

- #535 adds a read-only Team hours core function (aggregated in SQL so a year stays within the screen budget, #38) and a per-place on-time grace in the clock rules.
- #536 adds review tables (one numbered migration), `reviews.manage` and `reviews.write` capabilities, and vetKey-encrypted text fields; it depends on #535 for the facts.
- Mockup boards 61 and 62 on the [streamlined canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt) are approved.
