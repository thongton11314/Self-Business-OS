# Ask answers that look and read like Claude's chat, 2026-12-17

The owner asked how to make Ask's answers look and read better, "like the message response from Claude", and to check how Claude's own apps and Anthropic's docs handle it. Checked on `main` at `b0373fd`.

## Today on main

- `frontend/src/assistant/Ask.tsx` draws the answer as one plain-text block (`whitespace-pre-wrap`) inside a bordered box at 85% width, the same bubble shape as the question.
- The instructions in `canisters/organization/core/src/assistant.rs` (`SYSTEM`) ask for "a few short sentences of plain English, then the key numbers" and say "Periods are YYYYMM". They don't say which formatting to use, so any Markdown Claude writes (`**bold**`, `###`, pipe tables) shows as raw marks, and months can come out as `202611`.
- "How the numbers were worked out" is mixed into the paragraph. "Open this" links are plain grey buttons. While waiting the screen says "Working it out…".

## What Claude's own apps do (ideas marked "From Claude's apps" on the boards)

- The question sits in a bubble; the reply is open text across the reading column, not boxed.
- Replies render Markdown: small headings, bold, lists, tables with light rules that scroll sideways on a phone, with calm type and line spacing.
- Tool steps (searching, reading files) collapse into one line that opens on tap.
- An action row under each reply: copy, thumbs up or down, retry.
- Words stream in as they are written. A canister gets Claude's reply in one HTTPS outcall, so Ask shows live tool steps instead.
- The message box grows as you type; Enter sends, Shift+Enter adds a line.

## What Anthropic's prompting guide says

From [Prompting best practices, Control the format of responses](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices):

- Describe the format you want rather than what to avoid.
- Examples are one of the most reliable ways to steer format, tone and structure.
- The prompt's own style pulls the answer toward it.
- For fine control, spell out which Markdown to use and when.

So the proposal adds a short positive formatting rule and one worked sample answer to `SYSTEM`. It sits in the cached part of the instructions, so the cost per question barely moves.

## Mockups

| Board | What |
|---|---|
| [129](ask-answers-2026-12-17/129-side-panel-before-after.jpg) | Side panel, today and proposed: rendered heading, bold amounts, real table, bullets, caveat note, folded "How I worked this out", link cards, Copy and thumbs, follow-up questions |
| [130](ask-answers-2026-12-17/130-ask-page.jpg) | Ask page: one reading column, "How I worked this out" opened, a how-to answer as numbered steps, live tool steps while waiting, growing question box |
| [131](ask-answers-2026-12-17/131-phone-before-after.jpg) | Phone, today and proposed: tables scroll sideways, 44 px tap targets, voice and photo kept |
| [132](ask-answers-2026-12-17/132-what-an-answer-can-contain.jpg) | What an answer can contain (heading, bold, bullets, steps, table, note, links), what is never drawn (pictures, raw HTML, outside links, code), and the proposed writing rules |

The sample business, amounts and names are made up for the boards. The "today" panels show what the current screen does when Claude writes Markdown; they're illustrative, not a capture from staging.

## Build sketch (after approval)

- A small Markdown renderer in the frontend that turns the answer into React elements: headings, bold, italics, lists, tables, a "Worth knowing:" note. No HTML from the model is ever inserted, and links only go to in-app paths. No new outside library.
- The reply type gains the tool steps Ask already runs (names and periods only), so the app builds "How I worked this out" and the waiting steps itself.
- `SYSTEM` gains the formatting rule and one sample answer; the YYYYMM rule stays for tool arguments only.
- Copy, thumbs, Ask again, follow-up questions, growing box. Vietnamese strings for all new text.

Approved by the owner on 2026-12-17 with the recommended picks: [0090](../decisions/0090-ask-answers-like-claude-chat.md), decision issue #671, build issue #672.
