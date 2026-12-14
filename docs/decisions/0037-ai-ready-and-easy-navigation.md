# 0037. Every feature is AI-ready and easy to reach in the app

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project chat ("Remember that still preserve for AI enablement, and great for user experience to navigate via the app."), recorded in #334

## Decision

A standing rule for all remaining work, not one feature:

1. **AI-ready.** Every new feature is reachable by Ask Business OS and future agents through the same APIs a screen uses:
   - Logic lives in a core function that takes the caller's `Ctx`; the Candid endpoint, the screen and any Ask tool all call that one function. No logic only in the frontend, and no separate "AI path" with its own rules.
   - Reads and results are plain structured data (ids, amounts in cents, dates, statuses), so a tool can return them as JSON without scraping a screen.
   - Access, limits and audit are checked in that core function, so an agent gets exactly the caller's rights and nothing more. Ask stays read-only (decision 0015) until the owner approves more; actions an agent might take later go through the same guarded endpoints and approvals as a person.
   - When a feature adds a read that answers a common question, add or extend an Ask tool in `assistant.rs` (`tools()`), or note in the PR why not.
2. **Easy to navigate.** Every new screen is easy to find and get back from:
   - A place in the role-shaped menus (`frontend/src/nav/menus.ts`, decision 0016) or a clear link from the screen it belongs to, and from Home where it needs attention.
   - A real route, so links, tasks, emails and digests open the exact screen and tab (for example `/oversight?tab=directives`).
   - Tasks and records link to the screen where they are acted on; a person never has to hunt for where to answer something.
   - Keyboard and the ⌘K/Ctrl+K entry keep working; layouts follow the approved mockups.

## Why

The owner asked for both to be kept as the product grows. Ask already answers with the caller's access by calling the same core functions a screen calls; keeping new features on that pattern means agents can use them later without rework or a second permission model. Clear routes and links keep a growing app easy to use for people at every role.

## Rejected alternatives

- A separate API or bulk export for AI: a second set of rules to keep in step, and a way around access checks.
- Leaving navigation to each feature: screens become hard to find as the menu grows.

## Consequences

- The definition of ready and the PR template's "Choices I made" should say how a feature is reached by Ask and by navigation; CLAUDE.md lists this under the definition of done.
- Reviews check that no business rule sits only in the frontend.
- Affects every open feature issue, including #314 to #317 and #325 to #327.
