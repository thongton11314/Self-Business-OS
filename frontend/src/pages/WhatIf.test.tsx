import { render, screen } from "@testing-library/react";
import type { SavedScenarioView, ScenarioOutcomeView } from "../bindings/organization/organization";
import { CompareTable, Facts, display, newLever, parse } from "./WhatIf";

const outcome = (over: Partial<ScenarioOutcomeView> = {}): ScenarioOutcomeView => ({
  cash: BigInt64Array.from({ length: 36 }, (_, i) => 5_000_000n + BigInt(i) * 100_000n),
  pace_cash: BigInt64Array.from({ length: 36 }, (_, i) => 5_000_000n + BigInt(i) * 200_000n),
  profit_year1_cents: 24_890_000n,
  profit_3y_cents: 121_000_000n,
  pace_profit_year1_cents: 32_720_000n,
  pace_profit_3y_cents: 102_000_000n,
  lowest_cash_cents: 830_000n,
  lowest_month: 7,
  floor_cents: 2_500_000n,
  interest_cents: 1_234_500n,
  loan_owed_cents: 5_000_000n,
  pays_back_month: 26,
  monthly_revenue_cents: 10_000_000n,
  monthly_expense_cents: 8_000_000n,
  cash_today_cents: 5_000_000n,
  ...over,
});

test("inputs read dollars and percent and store cents and basis points", () => {
  expect(parse("8.5", "pct")).toBe(850n);
  expect(parse("$90,000", "money")).toBe(9_000_000n);
  expect(parse("2.5", "int")).toBeUndefined();
  expect(display(850n, "pct")).toBe("8.5");
  expect(display(9_000_000n, "money")).toBe("90000");
  expect(newLever("OpenLocation").__kind__).toBe("OpenLocation");
});

test("facts show lowest cash, interest, loan owed and payback, and warn under the floor", () => {
  render(<Facts o={outcome()} />);
  expect(screen.getByText("$8,300 in month 7")).toBeTruthy();
  expect(screen.getByText("$12,345")).toBeTruthy();
  expect(screen.getByText("Month 26")).toBeTruthy();
  expect(screen.getByRole("status").textContent).toMatch(/\$25,000 floor/);
});

test("never paying back says so", () => {
  render(<Facts o={outcome({ pays_back_month: undefined, lowest_cash_cents: 3_000_000n })} />);
  expect(screen.getByText("Not within 36 months")).toBeTruthy();
  expect(screen.queryByRole("status")).toBeNull();
});

test("compare lists the current pace and each saved scenario", () => {
  const saved: SavedScenarioView[] = [
    { id: 1n, scope_id: 1n, name: "Third location, half loan", levers: [], updated_by: "o", updated_at_ns: 0n, outcome: outcome() },
    { id: 2n, scope_id: 1n, name: "Hire 2 therapists", levers: [], updated_by: "o", updated_at_ns: 0n, outcome: outcome({ pays_back_month: 5 }) },
  ];
  render(<CompareTable pace={outcome()} saved={saved} />);
  expect(screen.getByText("Current pace")).toBeTruthy();
  expect(screen.getByText("Third location, half loan")).toBeTruthy();
  expect(screen.getAllByText("$1.21M").length).toBe(2);
  expect(screen.getByText("Month 5")).toBeTruthy();
});
