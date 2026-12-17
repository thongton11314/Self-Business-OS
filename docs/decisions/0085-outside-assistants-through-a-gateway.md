# 0085. Outside assistants reach Business OS through a small gateway canister

- Status: Accepted
- Approved: 2026-12-17 by the owner, on a decision card in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdX3nfHbsccfmU2Xk4sP7LyE) (owner access only), for [#655](https://github.com/thongton11314/Self-Business-OS/issues/655). Answers #525 Q4 and settles how [0015](0015-ai-assistant.md)'s "Outside assistants" row is built (#522).

## Decision

The owner's own Claude or ChatGPT uses Business OS through **DFINITY's ICP connector** (`https://mcp.internetcomputer.org/mcp`, Internet Identity sign-in). We build no MCP server, tokens or secret links of our own.

| Topic | Decision |
| --- | --- |
| What we publish | `/.well-known/ic-architecture` on the frontend lists **one** canister: a new small `assistant` gateway canister. The organization, files and directory canisters are **not** listed, so the connector refuses any direct call to them. |
| What the gateway offers | The same reads Ask already uses, plus `get_api_doc`. Nothing that approves, posts, pays, records a payment, changes access, settings or integrations, exports or erases. Ask's drafts open on a form in the person's browser, so outside assistants get them in a follow-up once a draft can reach the person another way. |
| How it reaches data | Each gateway method forwards to the organization canister with the caller's principal. The organization canister trusts only the gateway to forward (same pattern as `Access::FilesCanister`) and still runs the central guard for that person, so the person's role, places and limits apply. |
| Switch | Off by default in each install. Reuses Ask's admin settings: on or off for the business and per role. First release: owner only. |
| Audit | Every call through the gateway is logged as "via outside assistant" for the person; drafts as "prepared by the outside assistant for <person>". |
| Privacy | Replies through the gateway get the same redaction as Ask (names and contact details placeholdered where Ask does; SSNs, bank and card numbers, salary and home address never leave). |

## Why

The connector signs in as the person with the same principal as the browser (our derivation origin), so the organization canister cannot tell an assistant from the person, and the manifest opts in whole canisters, not methods. Listing the organization canister would give an outside AI every update the owner's role allows, and would drop the read-and-draft rule, the admin switch, the assistant audit line and redaction that 0015 and #522 promised. Text in bank lines, receipts and vendor names could steer an assistant with "Actions & questions" access into such a call. A gateway keeps all of these by construction while still using DFINITY's connector.

## Rejected alternatives

- List the organization canister as-is with a `get_api_doc`: smallest build, but full power of the person's sign-in and none of 0015's controls.
- Our own MCP endpoint with per-person tokens (#522 option A): more to build, long-lived bearer tokens to protect.
- Not now.

## Consequences

- One new canister on the confidential subnet: creation fee, idle burn and one extra inter-canister hop per call. Measured per [icp-playbook.md](../icp-playbook.md) and put to the owner before it is created on staging; production as always only by the owner.
- The manifest is generated in the deploy pipeline per network, served as `application/json`, and excluded from the app's catch-all page.
- Tool calls are update calls so each is audited and counted; the connector's "Questions only" sign-in blocks updates, so the owner signs in with "Actions & questions" (safe: the gateway changes nothing). `get_api_doc` is a composite query.
- How the two canisters stay in step (shared interface file checked in CI, an interface version on every call, one deploy for both): [assistant-notes.md](../design/assistant-notes.md#staying-in-step).
- No OQL surface for now.
- Build issue: #522 (scope and criteria updated to this record).
