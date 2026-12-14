# 0034. Per-person pay figures stay readable in the canister

- Status: Accepted
- Approved: 2026-12-14 by the owner, on the decision card in the project thread ("Keep readable, document it"), answering [#291](https://github.com/thongton11314/Self-Business-OS/issues/291) Q1

## Decision

What each person was paid (gross, tips, reimbursements, taxes, deductions, net and the cash part, from the payroll register import and on pay stubs) is stored readable in the organization canister. Pay rates and salaries stay sealed end to end with vetKeys, as [0003](0003-security-by-design.md) #12 says. The figures are listed in the data map (`privacy::DATA_MAP`, [privacy-notes.md](../design/privacy-notes.md)).

## Why

Posting payroll to the books and checking that the register adds up need the amounts in the canister, and pay stubs show them to the person. They sit on the confidential subnet, only the person and `payroll.read` holders (owner and HR) see them, and each view of someone else's stubs is audited.

## Rejected alternatives

- Seal them with vetKeys: stubs and posting would need the HR key opened in the browser every time, and the canister couldn't check the register.

## Consequences

- 0003 #12 covers pay rates, salaries, date of birth and home address, not the amounts paid.
- The data map test now flags new pay-looking columns (gross, net, tips, taxes, deductions, cash pay) until they're listed (#290).
