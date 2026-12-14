# 0046. Staff phone: one-tap sign-in, email-locked invites, a Today screen and time-off requests

- Status: Accepted
- Approved: 2026-12-14 by the owner, in the project chat ("Approve", answering the list that named the staff phone plan as item 2), for issue [#384](https://github.com/thongton11314/Self-Business-OS/issues/384), option "Approve all four"
- Builds on [0043](0043-staff-sign-in-stays-internet-identity.md), [0042](0042-owners-only-by-handover-with-confirmed-email.md) and [0045](0045-identity-link-beside-internet-identity.md). Amends [0044](0044-streamlined-menus-approvals-ask-profile-timeline.md) Q1 for the staff phone bar only

## Decision

| # | Topic | Answer |
|---|---|---|
| Q1 | One-tap sign-in | The sign-in and join pages show "Continue with Google", "Continue with Apple", "Continue with Microsoft" and "Use my phone's face or fingerprint" (Internet Identity's `openIdProvider` option; the last opens Internet Identity's own screen). The phone remembers which one it used last (the provider's name only). "Can't sign in?" points to the manager's new-device link (#376). The words "Internet Identity" and "passkey" leave the interface. Release waits until staging shows a person who joined through Internet Identity's own screen gets the same principal from the matching one-tap button. |
| Q2 | Email-locked invites | Joining with Google, Apple or Microsoft asks Internet Identity for that provider's verified email, checked in the canister (identity-attributes: Internet Identity's signature, our frontend origin, recent timestamp, single-use canister nonce). An invite to an email can only be redeemed by an account whose verified email matches it, and redeeming confirms the email (0042) with no separate link. Invites with no email (text or QR) always need a manager's approval after the person signs in. The provider each person joined with is recorded (0045). |
| Q3 | Staff Today screen | Staff-only people land on Today: clock in or out with the running time, this week's hours as a bar chart against 40, next payday with an estimate before taxes (hidden until tapped, worked out in the browser from the person's own sealed rate), time off, and "For you" tasks. The staff phone bar becomes Today, Time, Expenses, Ask, Me; Tasks moves into Today. |
| Q4 | Ask for time off | Staff pick days and a type (vacation, sick, unpaid) and send it to their manager. Approved requests show on Today and become payroll time off (#275) for the pay periods they fall in. No balances or accrual. |

Mockups: boards 50, 50b and 51 on the [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) canvas, approved with this answer.

## Why

Most staff use only a phone and don't know the technology. Fewer steps and plain words make sign-in easy, and locking invites to the invited account makes it tighter, not looser: a forwarded or leaked invite link is useless to anyone else.

## Rejected alternatives

- Sign-in only (Q1 and Q2), or everything but leave invites as they are: offered on the decision card, not chosen.
- Passwords or codes by text or email: ruled out by 0043.

## Consequences

- Task issues for each answer, under Organization and access (#57), Home and tasks (#63) and Time (#10).
- New canister methods `_internet_identity_sign_in_start` and `_internet_identity_sign_in_finish`, the `identity-attributes` crate, and a migration for the identity link and time-off requests.
- Open invites with an email made before this stay redeemable only by a matching verified email once Q2 ships; the release note says so.
