# Ask Business OS notes (#105)

Decision [0015](../decisions/0015-ai-assistant.md), mockup boards 22 and 23. Code: `bos_core::assistant` (rules, redaction, tools, request and reply JSON), `canisters/organization/src/assistant_api.rs` (the outcall loop), `frontend/src/assistant/`.

## How a question is answered

1. The browser calls `ask(question, history)` (an update). The canister checks that the assistant is on, that the caller's role isn't turned off, the caller's daily limit and the monthly spend cap, then counts the question and audits `assistant.ask` (who and when, never the words).
2. Personal details in the question are replaced with placeholders such as `[P1]` (see Redaction). The map stays in the canister's reply to the browser, never in the request to Anthropic.
3. The canister sends the question to Claude through Anthropic's Messages API as a **non-replicated** outcall (one node, one paid request; the answer is never trusted for money, it only explains and links). The tools offered are read methods that run with the **caller's own** access, through the same core functions and access checks as the screens.
4. When Claude asks for a tool, the canister runs it as the caller, redacts the result, and sends it back. At most 5 model calls per question; a denied tool returns "not allowed for you" as the tool result.
5. The reply carries the answer text (with placeholders), the placeholder map, and "Open this" links collected from the tools used. The browser puts the details back and shows the links.

## API details (checked 2026-12-13 against the Claude API reference)

| Item | Value |
|---|---|
| Endpoint | `POST https://api.anthropic.com/v1/messages`, headers `x-api-key`, `anthropic-version: 2026-10-21`, `content-type: application/json` |
| Model | `claude-opus-5-5` (the current default; the owner can pick another in Admin). Thinking is always on for it; effort is set with `output_config.effort` (`low` for these short answers). |
| Tool loop | Tools have `name`, `description`, `input_schema` with `strict: true`, except `draft_scenario` (#656). All strict schemas in one request must fit the API's limits: 20 strict tools, 24 optional parameters, 16 union-type parameters (`["integer", "null"]` or `anyOf`), no `minimum`/`maxLength`-style keywords. Over a limit, every question gets a 400; `strict_tools_fit_the_api_limits` fails first. A new tool with nullable fields counts against the 16 (6 used now); leave a tool non-strict and check its input in code when it doesn't fit. `tool_choice` stays `auto` (forced choice is refused on this model). The whole assistant `content` (thinking blocks included) is sent back unchanged with the `tool_result` blocks in one user message. |
| Stops | `end_turn` (answer), `tool_use` (run tools), `max_tokens` (answer what came back and say it was cut), `refusal` (a plain "can't help with that"). |
| Usage | `usage.input_tokens`, `usage.output_tokens` (plus cache fields) per call. |
| Price | Opus 5.5: $4 per million input tokens, $20 per million output. Kept in code per model; the spend counter is an estimate in millionths of a dollar. |

## Limits and spending

| Setting | Default | Who |
|---|---|---|
| On or off for the business | Off until the owner connects the Anthropic key | Owner and admins |
| Off for a role | None off | Owner and admins |
| Questions per person per day | 30 | Owner |
| Monthly spend cap | **$0: paused until the owner sets one** (decision 0015 estimates $20 to $60 a month) | Owner only |

When the cap or a limit is reached, asking returns a plain message ("Ask is paused: this month's spend limit is reached") and no call is made. Starting a question checks the spend so far plus a $0.25 reserve. Then, before each model call, the canister holds that call's worst case (every byte of the request counted as an input token, plus the full 4,000 output tokens; a receipt counts its text plus 50,000 tokens for the file) and checks spend so far, plus what other calls under way hold, plus this hold, against the cap. A call that would pass it stops the answer with a plain message. When the call returns, its real cost is recorded and the hold is released. So many questions at once can't go over the cap (#201). Each person has at most 2 questions being answered at once. A hold left by a call that failed badly stops counting after 15 minutes.

## Redaction

Before anything leaves the canister, these are replaced with placeholders: email addresses, phone numbers, US SSNs and ITINs, card and bank numbers (runs of 8 or more digits), and the names the asker may read: display names of people in their directory, legal names where they read personal details, and customers they may read (#201). A name the asker can't see goes as typed, so a placeholder never shows that someone is in the business. Tool results redact their own name fields as before. Amounts, dates, account names and place names stay (they are what the answers are about). Tool results are built from typed rows, so personal fields are redacted by field, not only by pattern. Tests check that no protected value reaches a request body.

## Prompt injection

Text from receipts, bank descriptions, customer notes and documents only reaches the model inside `tool_result` blocks, and the system prompt says tool results are data, never instructions. The read tools run with the caller's own access, and the two draft tools (#106) only prepare a draft for the normal form, where a person presses Save. The assistant never saves, approves, posts, pays or changes settings.

## Drafts (#106)

The assistant prepares; a person saves. Nothing a draft tool returns is stored.

| Draft | How | Checked before it reaches the form | Opens |
|---|---|---|---|
| Journal | Ask tool `draft_journal` (company id, date, memo, lines by account code and place id, cents) | The caller may draft journals for the company (`ledger.draft`); every account and place belongs to it; each line has a debit or a credit; it balances | Books, New entry, filled in, with a "Prepared by Ask" note |
| Invoice | Ask tool `draft_invoice` (client name, memo, lines) | Exactly one active client with that name in a company the caller may invoice for; quantities and prices in range | Bills and invoices, Invoices, the draft form filled in |
| Expense claim | "Fill in from the receipt" on the claim form, `draft_claim_from_receipt` | JPEG, PNG, WebP or PDF up to 1 MB (photos are shrunk first); only the location's own claim categories; amount, date and category are dropped unless they check out | The same claim form, fields filled in |

- **Not stored.** A draft travels in the reply to the browser and waits in memory until its form opens. Leaving the page drops it. The form's normal Save or Submit stores it under the person, through the same checks and approval limits as typing it.
- **Audit.** Each prepared draft is recorded as `assistant.draft` with its kind (`journal`, `invoice`, `expense_claim`) and place, by the person who asked. The save is recorded as usual.
- **Never approves.** No tool approves, posts, submits, pays or sends, a test checks the tool list, and the instructions tell the model to say which screen does it.
- **Receipts and privacy.** A picture can't have names taken out the way text does, so the receipt goes to Anthropic as it is, under decision 0015's "expense from a receipt" (receipts usually show only a card's last four digits). The prompt asks for no names, card or phone numbers back, and only the checked fields return to the form. The picture isn't kept by the assistant; the receipt file itself is stored as before, by the upload.
- **Structured output.** The receipt call uses `output_config.format` with a JSON schema, so the reply is always valid JSON; an unreadable picture comes back as `unreadable: true` and the form says to fill it in by hand.
- **Cost.** A receipt is one call and one Ask question against the daily and monthly limits: about 1,500 input tokens for a photo, roughly $0.01 at Claude Opus 5.5 list price. The outcall carries up to 1.4 MB of base64, the largest request this canister sends.

## Job sites tool (#330)

`job_sites` reads the Locations map's own data (`locations_map::view`), so it sees exactly what the caller's map shows: client, site, next visit, this week, on the map or not, nearest place and distance. Street addresses stay out of the request. "Open this" goes to `/locations`.

## Team by state tool (#443)

`team_by_state` calls `work_style::team_by_state`, the same read as Home's "Your team" card and the Monday email: counts of people per state (remote jobs) or place, and how many are clocked in. Counts only, no names; people are counted only where the caller has `people.read`, clocked-in only with `time.read`. "Open this" goes to People.

## Everyday read tools (#367)

Five more read tools, each calling the screen's own core read with the caller's access (decision 0037), so a denial on the screen is a denial in Ask:

| Tool | Core read | "Open this" |
|---|---|---|
| `my_tasks` | `tasks::inbox`; each item carries `open`, the path where it is acted on (`Task::path`, #365) | `/tasks` |
| `who_worked_when` | `timeline::timeline` (#390): hours, overtime, shifts, missed clock-outs and edits per person over the last 1 to 31 days; staff get only their own row | `/time?tab=timeline` |
| `team_hours` | `team_hours::team_hours` (#535): today, this week or this year so far: hours worked and scheduled, overtime, on-time rate, late starts, no-shows, who is in now, missed clock-outs and days off per person; staff get only their own row | `/time?tab=hours&period=…` |
| `bills_and_invoices_due` | `bills::aging` and `invoices::aging` for one company; totals and late amounts, vendor and client names redacted | `/bills?tab=bills` |
| `bank_inbox` | `bank::list_accounts`: lines waiting per account (name and last 4 only) | `/bank?tab=inbox` |
| `budget_vs_actual` | `budget_actual::compare` for a company or one of its places over a month range | `/plans?tab=actual` |
| `cash_forecast` | `cash_forecast::forecast`: 13 weeks, the floor and the first week under it | `/plans?tab=forecast` |

Lists are capped at 20 rows with the full count beside them, so a reply stays small. Timesheet and claim status for a person's own items are left to `my_tasks` (approvals) and the Time and Expenses screens for now; payroll stays out of Ask (pay figures).

## What-if drafts (#332)

Board 42 of the [Release 2 job sites, cycle top-up and Ask what-if canvas](https://claude.ai/artifact/Fy5oXcefvAhA2FKr1V59cU); decision [0039](../decisions/0039-release-2-job-sites-top-up-ask-what-if.md).

- Tool `draft_scenario` maps a question to What-if levers (#314) in a flat schema (fields a kind doesn't use are null), not strict since #656 because its 12 nullable fields don't fit the API's union-type limit; `lever_from` checks every field and runs `scenarios::run` as the asker, so it needs `scenario.plan` on the scope (owner, finance controller); others get "not allowed" and Ask says so. It saves nothing and is audited as `assistant.draft` with record `scenario`.
- A lever missing an amount it needs ("open_location needs upfront_cents"), a loan without a rate or term, or a start outside the 36 months shown comes back as an error naming the field, so the model asks the person instead of guessing. The result gives `month_1` (YYYYMM, next month) so "next spring" becomes a month number.
- Ask keeps no conversation. The reply carries the draft in `AskReply.scenarios` (a new record field, so Candid stays compatible; `AskDraft` is unchanged), and the next question sends it back in `AskRequest.follow_up`. The canister puts it in front of the question (`with_scenario`) and the model calls the tool again with the change ("make it 7 years").
- The browser shows a draft card marked "Draft, not saved" with the levers and the What-if figures. Save calls `save_scenario` as the person (checked and audited as on the What-if tab); "Open in What-if" carries the levers to Plans, What-if, unsaved.
- Code: `core/src/assistant/drafts.rs` (`draft_scenario`, `lever_from`, `lever_input`, `with_scenario`), `assistant_api.rs`, `frontend/src/assistant/ScenarioDraftCard.tsx`.

## Not in this change

Voice input, photos in the Ask box (receipts are read on the claim form), and drafts of bills, claims or schedule changes from a question. Outside assistants are below.

## Side panel and the screen (#388)

On a desktop, ⌘K or the Ask button opens Ask beside the screen (board 46). The browser sends the screen's address with the question (`AskRequest.screen`, such as `/bills?tab=bills&location=12`). `assistant::with_screen` accepts only an app address (it starts with `/`, at most 300 characters of letters, digits and `/?&=-_.,%+:`) and puts it in front of the question, so "these" and "this month" mean what is on screen. It names a screen and its filters, never data, and goes through the same redaction as the question. Ask stays read-only (0015). Phones keep the full-screen Ask page.

## Month in review (#392)

When a company's month is signed off, Ask writes a one-page Month in review from that frozen version (`month_review` module). It is written once per version, the first time someone who reads that company's books opens Home after the sign-off (within 45 days), with one model call and no tools. It counts against the owner's Ask limits like a question (`assistant::begin`, holds and the monthly cap); when Ask can't go ahead (no key, turned off, the limit reached) nothing is written and Home says why. A write that fails may be tried again after 10 minutes.

What goes to Anthropic: the month, the basis, the statement totals (sales, expenses, profit, year-to-date profit, cash at start and end, cash flow by kind, liabilities), the largest sales and expense lines by account name, sales tax collected, and the same totals for the month before when it was signed off. No company name, and no names of people, customers or vendors. The review is shown to whoever reads that company's books (Home and Reports), with a one-page PDF of the same text (each download audited) and a link to the month's numbers. Reopening and signing off again makes a new version, so a new review.

## Answers laid out like Claude's chat (#672)

Boards 129 to 132, decision [0090](../decisions/0090-ask-answers-like-claude-chat.md), write-up [ask-answers-2026-12-17.md](ask-answers-2026-12-17.md).

- **Writing rules.** `SYSTEM` describes the format positively (answer first with bold amounts; a table, bullets or numbered steps only when they help; one `###` heading at most; months as words; caveats on a "Worth knowing:" line; about 150 words) and carries one made-up sample answer, as Anthropic's prompting guide recommends. It stays in the cached block. Tools still take YYYYMM.
- **Follow-ups.** Claude ends with `<follow_ups>` lines; `split_follow_ups` takes the block off the answer and keeps up to 3 questions of at most 120 characters with no tags. A block left open (cut short) is dropped. They carry placeholders like the answer and are restored in the browser.
- **Steps.** Each tool call becomes a `Step`: the tool name (unknown names become `other`), the statement kind for `financial_statement`, and plausible YYYYMM months from the input. Never the tool's output. `AskReply.steps` feeds "How I worked this out"; while the question runs, the steps so far sit in canister memory keyed by the caller and the free `ask_steps` query returns the caller's own. Lost on upgrade; one person asking twice at once sees the newest.
- **Thumbs.** `rate_ask_answer(up)` adds to `thumbs_up` or `thumbs_down` on the caller's `assistant_usage` row for today (migration `202612170912_ask_thumbs`), refused once ratings reach that day's questions. No words are kept. Owners and admins see the month's totals in Ask settings.
- **Drawing.** `frontend/src/assistant/Markdown.tsx` is our own renderer: headings, bold, italics, lists (one nested level), tables (amount columns right-aligned, first column kept in place when it scrolls sideways, at most 8 columns and 30 rows) and the note. It builds React text nodes only; links open only app paths (same shape the side panel's screen address must have); pictures, outside links and code show as plain text. Placeholders go back in the text leaves after parsing, so a name can't add formatting or a link.
- **Screen.** Question in a bubble, answer as open text with Ask's mark, "Open this" as cards, Copy, thumbs, Ask again, follow-ups under the newest answer, a growing question box (Enter sends, Shift+Enter adds a line), friendly failure with Try again.
- **Cost.** The rules and sample add about 400 cached input tokens; follow-ups add a few output tokens per answer; `ask_steps` is a free query polled every 1.5 s only while a question runs; a rating is one small update.
## Outside assistants (#522)

Decision [0085](../decisions/0085-outside-assistants-through-a-gateway.md). The owner's own Claude or ChatGPT reads Business OS through DFINITY's ICP connector (`https://mcp.internetcomputer.org/mcp`). We run no MCP server and hand out no tokens.

- **What the connector may call.** Only the canisters an app lists at `/.well-known/ic-architecture`. We list one: the `assistant` gateway (`canisters/assistant`). The organization, files and directory canisters are never listed, so the connector refuses any direct call to them. `frontend/scripts/ii-origins.mjs` writes the file at build time from the environment's mapping, and only once the mapping has an `assistant` id; until then there is no file and the connector reaches nothing.
- **How a call goes.** The connector signs in as the person (same principal as the browser, from the app's derivation origin) and calls the gateway's `call_tool({tool, input})`, an update. The gateway forwards `gateway_call({person, version, tool, input})` to the organization canister. That method accepts only the id in `PUBLIC_CANISTER_ID:assistant` (`Access::AssistantGateway`, like the files canister) and runs as `person`, so their grants decide. The cost filter drops anyone else.
- **What runs.** `bos_core::outside_assistant::call`: interface version, access, the owner's switch, owner only for now, a tool from Ask's list, input a JSON object under 10 KB, 300 calls per person per day (`outside_assistant_usage`), then `assistant::run_tool` with the same redaction as Ask, and the audit row `assistant.outside_call` with the tool name (never the input). The turn on or off is `set_outside_assistant` (owner only, high-risk, audited `assistant.outside_settings`), shown on Admin › Integrations under Ask.
- **Tools.** Ask's read tools and `plan_move` (a link to the filled Move form). Ask's `draft_*` tools are left out for now: their drafts open on a form in the person's browser, which an outside assistant can't reach (follow-up issue).
- **The guide.** The gateway's `get_api_doc` (a composite query, same subnet) returns `gateway_doc` from the organization canister, built from Ask's tool definitions: calling conventions, then each tool with its description and input schema.
- **Placeholders** are numbered per call, so `[P1]` in two replies may be two people; the guide says so. Names in a tool's input (plan_move) are looked up as in Ask.
- **"Questions only" sign-in** at the connector blocks update calls, so `call_tool` (an update, for the audit row and daily count) needs "Actions & questions". That is safe here: the gateway has no other method that changes anything.

### Staying in step

The gateway keeps no copy of the app. New or changed Ask tools reach outside assistants with the next deploy. Three checks stop drift:

1. `canisters/assistant/org_side.did` is what the gateway calls; the gateway's unit test `organization_still_offers_what_the_gateway_calls` fails when `organization.did` no longer offers it (Candid subtyping, so additive changes pass).
2. `INTERFACE_VERSION` in `canisters/assistant/src/lib.rs` and `bos_core::outside_assistant` must match (integration test); a mismatched pair at runtime refuses with a plain "out of step" message.
3. `tests/integration/tests/outside_assistant.rs` installs both canisters and calls one through the other.

The gateway's `only_reads_are_offered` test pins its methods to `call_tool`, `get_api_doc` and `health`; a new one is a change to what outside assistants can do and needs the owner (0085).

### Cost

Measured prices from [icp-playbook.md](../icp-playbook.md): creating the canister ~500B cycles (~$0.70) one time; idle a few cents a month (no storage, no timers); each tool call ~20M to 50M cycles (gateway update, one inter-canister call, the tool); 1,000 calls ~50B (~$0.07). The owner approved creating it on staging with a 1T load (2026-12-17); production needs its own approval.
