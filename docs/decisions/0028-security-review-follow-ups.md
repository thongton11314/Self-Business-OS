# 0028. Security review follow-ups: bank lines, Admin grants, invoice links, release tags

- Status: Accepted
- Approved: 2026-12-13 by the owner, in the [project chat](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd) ("Follow your recommendation to approve review"), answering [#205](https://github.com/thongton11314/Self-Business-OS/issues/205); the owner's words are copied there

## Decision

| # | Question (#205) | Answer | Work |
|---|---|---|---|
| 1 | Bank inbox lines posted by one person | Lines from a file import are matched or filed by someone other than whoever imported them; a bank account maps only to an account marked as a bank or card account; changing that mapping waits 24 hours and emails the owner. SimpleFIN and Plaid feed lines are unchanged | #211 |
| 2 | Admin giving powerful roles | Grants an Admin gives that carry HR private details (`people.personal.read`) or posting rights (`ledger.post`) wait 24 hours, cancellable, like Admin grants; every grant emails the owner | #198 |
| 3 | Client invoice links | Links can be revoked or replaced, stop working 90 days after the invoice is paid, and each view is logged, like CPA share links (0003 #14) | #212 |
| 4 | Who can tag a release | The owner adds a GitHub tag rule so only they create `v*` tags, and the production deploy script refuses a tag that isn't on `main` | #35 |

## Why

The pre-production security review (#48, [findings](../security/review-2026-12-13.md)) found that one accountant could post large entries alone through the bank inbox, an Admin could give a second identity of their own HR or Accountant access at once, invoice links never expired, and anyone with write access could tag a release. Each answer closes the gap with the same pattern the app already uses elsewhere (four-eyes, 24-hour waits with an owner email, expiring logged links).

## Rejected alternatives

- Approval for every filed bank line over the person's journal limit, feeds included (#205 1B): slows the daily bank work for little gain over 1A.
- Email only for Admin-given grants (#205 2B), keeping invoice links as they are (3B), and only the script check for tags (4B).

## Consequences

- Decision 0016's "subledgers post without a second approver" no longer covers lines from a bank file import.
- The release thread's #35 adds the tag check; the tag rule is an owner step in GitHub settings, listed in the hosting runbook.
