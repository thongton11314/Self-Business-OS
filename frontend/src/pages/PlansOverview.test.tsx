import { BudgetStatus, type BudgetComparisonView, type BudgetVersionView, type CashForecastView, type ScenarioOutcomeView } from "../bindings/organization/organization";
import { translate } from "../i18n";
import { cashSentence, leverFrom, monthAgainstPlan, placeState, resultLines } from "./PlansOverview";

const t = (k: Parameters<typeof translate>[1], v?: Record<string, string | number>) => translate("en", k, v);

const week = (start: string, cash: bigint) => ({
  start,
  cash_end_cents: cash,
  known_in_cents: 0n,
  known_out_cents: 0n,
  budget_in_cents: 0n,
  budget_out_cents: 0n,
  high_end_cents: undefined,
  low_end_cents: undefined,
});
const forecast = (p: Partial<CashForecastView> = {}): CashForecastView => ({
  cash_today_cents: 5_000_000n,
  lowest_cents: 2_640_000n,
  lowest_week: 1,
  range_months: 6,
  floor_cents: 2_000_000n,
  under_floor_week: undefined,
  with_budget: true,
  weeks: [week("2027-02-02", 3_000_000n), week("2027-02-09", 2_640_000n)],
  ...p,
});

test("cash is one sentence: above the floor, under it, or no floor yet", () => {
  expect(cashSentence(forecast(), t)).toEqual({ text: "Cash stays above your $20,000 floor. Lowest is $26,400, the week of Feb 9.", warn: false });
  expect(cashSentence(forecast({ under_floor_week: 0 }), t)).toEqual({ text: "Cash may fall under your $20,000 floor the week of Feb 2.", warn: true });
  expect(cashSentence(forecast({ floor_cents: undefined }), t).text).toBe("Lowest cash is $26,400, the week of Feb 9. Set a cash floor to be warned.");
});

const v = (status: BudgetStatus, version = 1): BudgetVersionView => ({
  id: BigInt(version),
  version,
  status,
  note: "",
  updated_by: "Dana",
  updated_at_ns: 1n,
  decided_by: undefined,
  decided_at_ns: undefined,
  money_in_cents: 74_200_000n,
  money_out_cents: 64_550_000n,
});

test("a place's card follows its newest open version", () => {
  expect(placeState([]).kind).toBe("none");
  expect(placeState([v(BudgetStatus.Superseded)]).kind).toBe("none");
  expect(placeState([v(BudgetStatus.Draft, 2), v(BudgetStatus.Superseded)]).kind).toBe("draft");
  expect(placeState([v(BudgetStatus.Returned)]).kind).toBe("draft");
  expect(placeState([v(BudgetStatus.Submitted)]).kind).toBe("waiting");
  expect(placeState([v(BudgetStatus.Approved)]).kind).toBe("approved");
});

test("this month against plan names the largest overspend", () => {
  const row = (name: string, revenue: boolean, budget: bigint, actual: bigint) => ({ account_id: 1n, code: "", name, revenue, budget_cents: budget, actual_cents: actual, over: actual > budget });
  const c = {
    categories: [row("Sales", true, 1_000_000n, 1_040_000n), row("Supplies", false, 840_000n, 958_000n), row("Rent", false, 2_000_000n, 1_800_000n), row("Utilities", false, 100_000n, 110_000n)],
  } as unknown as BudgetComparisonView;
  const m = monthAgainstPlan(c);
  expect(m.salesPct).toBe(104);
  expect(m.spendPct).toBe(98);
  expect(m.worst).toEqual({ name: "Supplies", over: 118_000n, pct: 14 });
});

test("a change is built from plain fields, and waits until every box is filled", () => {
  expect(leverFrom("ChangePrices", {}, "Raise prices")).toBeUndefined();
  expect(leverFrom("ChangePrices", { change_bp: "5%" }, "Raise prices")).toEqual({ __kind__: "ChangePrices", ChangePrices: { change_bp: 500n, start_month: 1 } });
  expect(leverFrom("Hire", { monthly_cost_cents: "4,200" }, "Hire")).toBeUndefined();
  const hire = leverFrom("Hire", { monthly_cost_cents: "4,200", monthly_revenue_cents: "$6000" }, "Hire someone");
  expect(hire).toMatchObject({ __kind__: "Hire", Hire: { count: 1, monthly_cost_cents: 420_000n, monthly_revenue_cents: 600_000n } });
  expect(leverFrom("LoseClient", { monthly_revenue_cents: "abc" }, "Sales drop")).toBeUndefined();
});

test("the result reads as profit and cash in plain words", () => {
  const o = {
    profit_year1_cents: 13_800_000n,
    pace_profit_year1_cents: 10_000_000n,
    pays_back_month: 5,
    floor_cents: 2_000_000n,
    lowest_cash_cents: 2_210_000n,
    lowest_month: 4,
  } as ScenarioOutcomeView;
  expect(resultLines(o, t)).toEqual({ profit: "About $38,000 more profit in the first year. Pays back in month 5.", cash: "Lowest cash would be $22,100, in month 4.", warn: false });
  const under = resultLines({ ...o, profit_year1_cents: 7_300_000n, pays_back_month: undefined, lowest_cash_cents: 1_000_000n }, t);
  expect(under).toEqual({ profit: "About $27,000 less profit in the first year.", cash: "Cash would fall under your $20,000 floor in month 4.", warn: true });
});
