# 0015. AI assistant: ask, open the screen, draft; manual stays complete

- Status: Accepted (schedule-change drafts wait for shift schedules in Release 2, per [0016](0016-design-review-answers.md))
- Approved: 2026-12-12 by the owner, on decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd3tPvYTC1BSdZhS26jRmcrp) (owner access only), for issue #27. Amends [0003](0003-security-by-design.md) (a new outside service and its controls) and [0004](0004-functionality-and-releases.md) (a new module).

## Decision

| Topic | Decision |
| --- | --- |
| What it does | **Answer, open the screen, draft.** People ask in plain words from ⌘K on desktop or the Ask button on phone (typing, voice or a photo). The assistant answers with numbers and an "Open this" link to the normal screen with filters set, and fills in drafts on the same forms a person uses (expense from a receipt, invoice, journal, schedule change; what-if scenarios once they ship in Release 2). A person always presses the normal Save, Submit, Approve or Pay button. It never saves, approves, pays, posts, or changes roles, settings or integrations by itself. |
| Model | **Claude**, through Anthropic's API, called from the canister. Before a request leaves Business OS, names, contact details, SSNs, bank and card numbers, salary and home address are replaced with placeholders, and put back only in the user's browser. Anthropic does not train on API data. |
| Who | **Everyone in Release 1**: owner, managers, accountant, HR and staff. Each person's assistant sees and does only what that person's role grants, through the same canister methods and the same central guard as the screens. |
| Manual | Every screen and action works without the assistant. The admin can turn it off for the whole business or for one role. |
| Audit | Every assistant draft is logged as "prepared by the assistant for <person>", and the save is logged under the person who pressed the button. |
| Outside assistants | **Release 2**: a connector (MCP) so the owner's own Claude or ChatGPT can read and draft in Business OS with their Internet Identity sign-in, under the same role limits and confirm rules. Off until the admin turns it on. Built through DFINITY's ICP connector and a gateway canister ([0085](0085-outside-assistants-through-a-gateway.md)). |

## Why

The owner wants most work to start from a question while every manual path stays. Drafting through the normal forms keeps the approved controls (maker-checker, amount limits, role guard, audit) in force, because the assistant can only reach what the person could reach and every change still goes through a person. Claude gives the best answers; removing personal details first keeps the privacy promise of the confidential subnet as far as possible.

## Rejected alternatives

- Open model on the Internet Computer's LLM canister: data stays on ICP and it is free for now, but answers and multi-step drafting are weaker.
- Both models (ICP for simple, Claude for deep): more to build and to explain.
- Answer and navigate only: leaves most of the typing in place.
- Acting alone under limits: mistakes would land in the books without a person.
- Owner and managers only, or AI in Release 2: staff gain most from receipt drafting and "how do I" answers.

## Consequences

- Security controls added to 0003's list:
  - The Anthropic API key is stored like other integration tokens: entered once in the admin portal, write-only, never returned or logged.
  - Redaction runs in the canister before the outcall; a test suite checks that no protected field reaches the request.
  - Text from receipts, documents, emails and bank descriptions is passed to the model as data, never as instructions; the assistant's only tools are the person's own read methods and draft-creating methods.
  - Per-user daily request limits and a monthly spend cap set by the owner; usage shows in Admin.
  - Outcalls to the API are non-replicated or proxied so one question is one paid request; the exact route is settled in the build spike.
- Spending: Claude API use, estimated at $20 to $60 a month at current size (an estimate, not a quote). The owner sets the cap.
- Design rule for all features: every screen action is also a clear, typed canister method with a plain description, so the assistant (and the Release 2 connector) can use it. This is what makes the app agent friendly.
- Mockup boards 22 (Ask Business OS, desktop) and 23 (Ask on phone).
