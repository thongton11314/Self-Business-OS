# 0031. Payroll: a manual dashboard and file export by default, provider APIs optional

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdReqpb9JU26FdqgT6wfYqFN) (owner access only). On the decision card the owner chose "Gusto Plus with file handoff, and apply for the Gusto API", then clarified: "Gusto API or any other API is optional. However make manual dashboard and export as default". Settles the payroll-route question left open by [0020](0020-integrations-and-test-merges.md). Recorded in #256.

## Decision

| Topic | Decision |
| --- | --- |
| Default route | Business OS has a **payroll dashboard** for each pay period: approved hours, overtime, time off, cash tips, pay changes, and each person's deposit, cash or split. The owner reviews and approves the period there. |
| Out to the provider | Approval produces an **export file** for any payroll provider: a provider-neutral CSV, plus a preset in the layout Gusto's payroll import accepts. The owner uploads it in the provider and submits payroll there. |
| Back into Business OS | After payroll runs, the owner imports the provider's **payroll register** file. Business OS posts wages, taxes and the cash part to the books per location, and attaches pay stubs to each person's profile. |
| Provider | Any provider that imports and exports files. The owner plans to use Gusto Plus, which is the owner's own subscription (list price $80 a month plus $12 per person). |
| APIs | Gusto's API, or any other provider's, is an **optional add-on** later. Applying for Gusto API access is the owner's choice, from the owner's own Gusto developer account. No Release 2 work depends on it. |

## Why

- Gusto's API is restricted to approved partners, and approval isn't guaranteed (0020). The file route works today with no approval and no extra cost.
- A provider-neutral file keeps the owner free to change providers. It also works for future customer installs that use another provider.
- Staff and managers still work only in Business OS (clock in, approve hours). Only the final payroll submit happens in the provider.

## Rejected alternatives

- **Gusto API as the default.** It depends on a partner approval that may never come, and it would block Release 2.
- **Embedded payroll (Check, Gusto Embedded).** Priced by sales quote and built for software sellers. Worth revisiting only if Business OS is sold to other businesses (0022).

## Consequences

- Release 2 payroll issues are filed under epic #12: the dashboard and approval, export files (neutral and the Gusto preset), register import and posting to the books, pay stubs, and cash or split pay.
- Mockup board 21 shows "Gusto pays" and taxes before the provider runs payroll. It is revised for the manual flow (export, then import results) and goes to the owner for approval before building.
- The design doc's payroll section ("Gusto Plus, connected to Business OS") is read through this record: "connected" means the file handoff unless the optional API is added later.
- No provider keys are needed for the default route. If an API is added later, its keys follow [integrations.md](../integrations.md): the owner pastes them into the app.
