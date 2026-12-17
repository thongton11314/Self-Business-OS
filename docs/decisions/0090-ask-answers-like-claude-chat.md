# 0090. Ask's answers are laid out like Claude's chat replies

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSd4P157hmgKRagEMrLd9GerS) (decision card "Approve the Ask answer mockups, boards 129 to 132?", option "Approve all, my picks"); decision issue #671

## Decision

Boards 129 to 132 ([write-up](../design/ask-answers-2026-12-17.md)) are approved, with the recommended answer to each question in #671:

| Topic | Decision |
| --- | --- |
| Layout | The question sits in a bubble; the answer is open text with a heading, bold key amounts, tables, lists and a "Worth knowing:" note; "How I worked this out" folded by default; link cards; Copy, thumbs up or down, Ask again; 2 or 3 follow-up questions; a question box that grows. Side panel, Ask page and phone alike. |
| Drawing answers | **Our own small renderer**, no outside Markdown library. It knows only headings, bold, italics, lists, tables and the note; it never inserts HTML, and links go only to Business OS paths. Pictures, raw HTML, outside links and code show as plain text. |
| Thumbs | **Counts only**: ups and downs per person per day, never more than that day's questions; owners and admins see month totals in Ask settings. No question or answer text is kept. |
| Follow-ups | **Claude suggests them** in the same reply, a few extra words per answer. |
| Waiting | Live tool steps instead of streamed words, since a canister gets Claude's reply in one outcall. |
| Writing rules | Ask's instructions describe the format positively with one sample answer, as Anthropic's prompting guide recommends. |

## Why

Today the Markdown Claude writes shows as raw marks and months as YYYYMM. Claude's own apps show what a readable answer looks like, and the owner asked for that. Our own renderer keeps third-party code out and makes injected HTML impossible; counts-only thumbs keep no extra personal data.

## Rejected alternatives

- An outside Markdown library (react-markdown and plugins): more formats, but new third-party code in the app and more to audit.
- Keeping thumbs-down questions and answers to improve the instructions: useful, but stores text people typed.
- Fixed follow-up suggestions by topic: no tokens, but often off the point.
- A structured JSON reply drawn as fixed tiles: more rigid than Markdown and further from Claude's chat.

## Consequences

- Build issue #672. `assistant_usage` gains thumbs counts (migration); a query returns the caller's own tool steps in progress, held in memory only.
- Any later Ask surface (Month in review, the Release 2 connector) can reuse the renderer and the same format rules.
