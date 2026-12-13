import { NodeKindKey, AccountTypeKey, type AccountView, type NodeView } from "../bindings/organization/organization";
import { blankLine, checkDraft, fiscalYearStart, money, parseMoney, periodLabel, periodOf, readTrialBalanceCsv, toJournalLines, trialBalanceTemplate } from "./money";

const acct = (id: bigint, code: string, archived = false): AccountView => ({ id, legal_entity_id: 1n, code, name: `Account ${code}`, archived, account_type: AccountTypeKey.Asset, bank: false });
const unit = (id: bigint, name: string): NodeView => ({ id, name, kind: NodeKindKey.Location, time_zone: "America/Chicago", archived: false, legal_entity_id: 1n });

test("formats and parses money in cents", () => {
  expect(money(123456n)).toBe("$1,234.56");
  expect(money(-5n, true)).toBe("($0.05)");
  expect(parseMoney("$1,234.5")).toBe(123450n);
  expect(parseMoney("")).toBe(0n);
  expect(parseMoney("12.345")).toBeNull();
  expect(parseMoney("abc")).toBeNull();
});

test("months", () => {
  expect(periodLabel(202611)).toBe("Nov 2026");
  expect(periodOf("2026-03-09")).toBe(202603);
  expect(periodOf("March")).toBeNull();
  expect(fiscalYearStart(202611, 7)).toBe(202607);
  expect(fiscalYearStart(202603, 7)).toBe(202507);
});

test("a draft is ready only when it balances and every line is complete", () => {
  const l = (a: string, d: string, c: string) => ({ ...blankLine("5"), accountId: a, debit: d, credit: c });
  const off = checkDraft([l("1", "100", ""), l("2", "", "90")]);
  expect(off.ready).toBe(false);
  expect(off.difference).toBe(1000n);
  const both = checkDraft([l("1", "100", "100"), l("2", "", "100")]);
  expect(both.problems).toContain("Line 1: enter a debit or a credit");
  const good = checkDraft([l("1", "100", ""), l("2", "", "100"), blankLine("5")]);
  expect(good.ready).toBe(true);
  expect(toJournalLines([l("1", "100", ""), l("2", "", "100"), blankLine("5")])).toHaveLength(2);
  expect(checkDraft([l("1", "100", ""), { ...l("2", "", "100"), unitId: "" }]).problems).toContain("Line 2: pick a location");
});

test("reads a trial balance file and refuses one that doesn't balance", () => {
  const accounts = [acct(1n, "1000"), acct(2n, "3950"), acct(3n, "9999", true)];
  const units = [unit(5n, "Location 1")];
  const ok = readTrialBalanceCsv("account,name,location,debit,credit\n1000,Cash,Location 1,500.00,\n3950,Equity,location 1,,500\n1010,Empty,Location 1,,\n", accounts, units);
  expect(ok.errors).toEqual([]);
  expect(ok.lines).toHaveLength(2);
  expect(ok.debits).toBe(50000n);
  const off = readTrialBalanceCsv("account,location,debit,credit\n1000,Location 1,500,\n3950,Location 1,,400\n", accounts, units);
  expect(off.errors).toEqual(["Debits and credits differ by $100.00"]);
  const bad = readTrialBalanceCsv("account,location,debit,credit\n9999,Location 1,5,\n1000,Nowhere,,5\n", accounts, units);
  expect(bad.errors).toHaveLength(2);
  expect(readTrialBalanceCsv("a,b\n", accounts, units).errors[0]).toMatch(/first row/);
  expect(trialBalanceTemplate(accounts, "Location 1").split("\n")).toHaveLength(4);
});
