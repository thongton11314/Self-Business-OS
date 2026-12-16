# 0083. A second person checks the books only when there is one

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread ("Yes point 3", answering the proposal to keep the second-person rule for companies with staff and let a solo owner approve their own entries); mockup board 127 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); mockups for the rest of the bookkeeping changes wait in #635
- Changes the four-eyes rule in [ledger-notes.md](../design/ledger-notes.md) (#68), the second person on imported bank lines and rules from [0028](0028-security-review-follow-ups.md) #1 (#211), and the reconciliation sign-off by someone else (#89), for companies with only one person who can work the books. [0028](0028-security-review-follow-ups.md) stays in force everywhere else.

## Decision

A company's bookkeeping entries need a second person only while that company has **two or more people who can work its books**. When one person is the only one, they approve their own work, and each such approval is marked.

| | Rule |
|---|---|
| Who counts | People with an active role at the company (or above it, such as the owner) that can make or approve journals, operate the bank inbox or sign off a reconciliation. Read-only roles, such as an outside CPA who can only read, don't count. |
| What it covers | Journals (made and approved by the same person), bank rules (saved and approved), lines from an imported bank file (imported and filed), month-end reconciliations (prepared and signed off), and money in or out entered on the plain forms once they're built (#635). |
| Self-approval | Allowed only when the person is the only one who counts. The approval says so on the screen, is audited as **Self-approved** with the reason, and is listed in the month's CPA package. |
| A second person arrives | Checks turn on for new entries the moment a second person counts. Anything still waiting then needs that person. The owner gets one note on Home. |
| Back to one | When the second person's role ends, self-approval comes back. Every switch is audited. |
| What stays | Approval limits ($5,000, $25,000, owner), the 24-hour wait before reopening a closed month, refusal when someone tries to approve another person's work above their limit, and every other 24-hour wait from 0028. |

## Why

A business with one person on the books can't get a second person to approve anything, so today's rule stops a solo owner from posting a journal or signing off a month. QuickBooks and Xero leave approvals off by default and let you turn them on. This keeps the control wherever a second person exists, and keeps a record wherever one doesn't.

## Rejected alternatives

- Keep the rule for everyone: a solo owner can't finish their own books.
- Turn approvals off by default, as QuickBooks and Xero do: loses the control that 0028 added for companies that have staff.
- A setting the owner turns on or off: easy to leave off by mistake once staff join. Counting people decides it automatically.

## Consequences

- Backend: one guard (`can_self_approve(company, person)`) in the access core, used by the journal, bank rule, bank line, reconciliation and future money-form approvals, so the screen, the endpoint and any Ask tool agree ([0037](0037-ai-ready-and-easy-navigation.md)). New audit reason `self_approved_sole_bookkeeper`, and an audited event when a company switches between one and two or more.
- Screens: Settings › Approvals lists each company, who counts and how many entries were self-approved this month (board 127). The CPA package gains a self-approved list.
- Build follows the mockup approval in #635 and is filed with it; the role-per-place change in flight (#634) decides which roles count at each place, and this rule reads from it.
