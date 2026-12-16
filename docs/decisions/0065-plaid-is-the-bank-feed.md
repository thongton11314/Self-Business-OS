# 0065. Plaid is the bank feed; SimpleFIN stays as a backup

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project chat ("Bank should be used Plaid"), answering [#176](https://github.com/thongton11314/Self-Business-OS/issues/176); SimpleFIN kept off as a backup chosen by the owner on the thread's decision card the same day. Amends [0020](0020-integrations-and-test-merges.md) #2.

## Decision

| Part | What we do |
|---|---|
| Main feed | Real bank accounts connect through **Plaid** (Plaid Link on Admin > Integrations, #88). Setup steps, docs and help point to Plaid first. |
| SimpleFIN | Stays built but is not set up by default. It is the backup for a bank Plaid can't reach, or for banks past Plaid's free Trial while the owner hasn't chosen paid Plaid. |
| File import | Unchanged: CSV, OFX and Excel stay the fallback for any bank. |
| Plan | Plaid's free **Trial** (US and Canada, 10 bank connections). Removing a bank doesn't free a Trial slot, so connect only real banks on the live key; test with the Sandbox key. |
| Billing | Applying for Plaid Production can't be undone and starts per-bank monthly billing. It still waits for the owner's separate yes ([0020](0020-integrations-and-test-merges.md) #2). |

## Why

The owner asked for Plaid. It opens its own sign-in window inside the app, covers US and Canadian banks, and needs no separate site to manage. The code for both feeds is already merged, so this changes the default, not the build.

## Rejected alternatives

- SimpleFIN as the main feed: cheaper (about $15 a year) but the owner chose Plaid.
- Removing SimpleFIN: the owner chose to keep it as an off-by-default backup, because the Trial's 10 connections are counted for life.

## Consequences

- The owner creates a Plaid account and pastes keys on the Integrations page (#176): the Sandbox key on staging first, then the Trial (live) key. Keys never go in chat, issues or GitHub.
- Staging's bank check uses Plaid Sandbox (`user_good` / `pass_good`) instead of SimpleFIN's demo token once the sandbox key is in.
- [integrations.md](../integrations.md), [STATUS.md](../STATUS.md).
