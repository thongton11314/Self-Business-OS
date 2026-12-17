# 0097. Insights without Compare locations; tab bars start at the left

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project thread ("For Insight, we may not need 'Compare locations'" and "move the sub-navigation bar ... to be from left instead of far right, similar to other navigation section"); built in #703

## Decision

| Item | Was | Now |
|---|---|---|
| Insights menu | Overview, Dashboards, Compare locations, Map, Plans ([0067](0067-left-menu-grouped-by-the-work.md)) | Overview, Dashboards, Directives and reviews, Map, Plans |
| `/oversight` | Tabs Compare, Directives, Reviews, opening on Compare, tab bar at the far right beside the title | Tabs Directives and Reviews, opening on Directives; the title is "Directives and reviews" and the tab bar sits under it from the left |
| Home's Locations card | "Compare locations side by side" link | No link (Insights › Overview splits growth by location) |
| Regions and districts editor | Inside the Compare tab | Settings › Business setup, under companies and locations (`#regions`) |

Old `/oversight?tab=compare` links open Directives. Every tab bar sits under its page title, from the left edge (`nav/Tabs`, #371).

## Why

The owner didn't use Compare locations: Insights › Overview already sets locations side by side. A tab bar at the far right of one page, when every other section puts it under the title on the left, was hard to find.

## Rejected alternatives

- Keep Compare but hide it from the menu: leaves a screen nobody reaches.
- Drop the regions and districts editor with Compare: leaves groups and their Oversee grants with no place to change them.
- Move only the tab bar: the owner asked for both.

## Consequences

- The regions and districts editor moved, unchanged, to Settings › Business setup, under companies and locations. The canister keeps `groups`, `compare_group` and the group endpoints; existing groups and Oversee grants keep working. The side-by-side Compare table is gone (its code is in git history before #703).
- The Insights name and its other items (Overview with Customers and loyalty, Dashboards, Map, Plans) are unchanged.
- Amends the Insights row of [0067](0067-left-menu-grouped-by-the-work.md) and the Insights part of [0044](0044-streamlined-menus-approvals-ask-profile-timeline.md) Q1; the rest of both stands.
