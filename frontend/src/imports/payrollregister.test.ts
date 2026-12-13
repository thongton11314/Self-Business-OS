import { parseCsv } from "./batch";
import { applyRegisterMapping, guessRegisterMapping, parseHours } from "./payrollregister";

const gusto = parseCsv(
  [
    "Employee,Gusto Employee ID,Pay Period Start,Pay Period End,Total Hours,Gross Earnings,Cash Tips,Paycheck Tips,Reimbursements,Employee Taxes,Employee Deductions,Employer Taxes,Net Pay",
    "Ann Lee,G-1,12/07/2026,12/13/2026,45.00,1000.00,50.00,0,25.00,150.00,10.00,80.00,815.00",
    "Ann Lee,G-1,12/07/2026,12/13/2026,0,100.00,0,0,0,0,0,7.65,100.00",
    ",,,,,,,,,,,,",
    "Total,,,,45.00,1100.00,50.00,0,25.00,150.00,10.00,87.65,915.00",
  ].join("\n"),
);

test("Gusto's payroll journal columns are recognized", () => {
  const m = guessRegisterMapping(Object.keys(gusto[0]));
  expect(m).toMatchObject({
    provider_id: "Gusto Employee ID",
    gross: "Gross Earnings",
    employee_taxes: "Employee Taxes",
    employer_taxes: "Employer Taxes",
    net: "Net Pay",
    deductions: "Employee Deductions",
    cash_tips: "Cash Tips",
    paycheck_tips: "Paycheck Tips",
    reimbursements: "Reimbursements",
    hours: "Total Hours",
    period_start: "Pay Period Start",
    period_end: "Pay Period End",
  });
});

test("rows map to cents and minutes; totals and blank rows are skipped", () => {
  const out = applyRegisterMapping(gusto, guessRegisterMapping(Object.keys(gusto[0])));
  expect(out.bad).toEqual([]);
  expect(out.skipped).toBe(2);
  expect(out.rows).toHaveLength(2);
  expect(out.rows[0]).toMatchObject({
    provider_id: "G-1",
    gross_cents: 100_000n,
    cash_tips_cents: 5_000n,
    reimbursement_cents: 2_500n,
    employee_taxes_cents: 15_000n,
    deductions_cents: 1_000n,
    employer_taxes_cents: 8_000n,
    net_cents: 81_500n,
    cash_pay_cents: 0n,
    minutes: 2700n,
    period_start: "2026-12-07",
    period_end: "2026-12-13",
  });
});

test("bad cells are reported by line, not sent", () => {
  const rows = parseCsv("Employee ID,Gross,Employee Taxes,Employer Taxes,Net Pay,Hours\nE1,abc,1,1,1,2\nE2,10,1,1,8,x\nE3,10,1,1,8,1.5");
  const out = applyRegisterMapping(rows, guessRegisterMapping(Object.keys(rows[0])));
  expect(out.bad).toEqual([
    { line: 2, reason: "gross isn't an amount" },
    { line: 3, reason: "hours aren't a number" },
  ]);
  expect(out.rows.map((r) => [r.provider_id, r.minutes])).toEqual([["E3", 90n]]);
});

test("hours parse to whole minutes", () => {
  expect(parseHours("40")).toBe(2400n);
  expect(parseHours("7.25")).toBe(435n);
  expect(parseHours("1,000.5")).toBe(60030n);
  expect(parseHours("-1")).toBeUndefined();
});
