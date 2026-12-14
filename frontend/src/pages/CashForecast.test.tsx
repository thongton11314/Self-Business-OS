import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { CashForecastView } from "../bindings/organization/organization";
import { ForecastScreen, knownOnly } from "./CashForecast";

const week = (i: number, cash: bigint, ranged = true) => ({
  start: `2027-11-${String(1 + i).padStart(2, "0")}`,
  known_in_cents: 100_000n,
  budget_in_cents: 500_000n,
  known_out_cents: 200_000n,
  budget_out_cents: 300_000n,
  cash_end_cents: cash,
  low_end_cents: ranged ? cash - 300_000n : undefined,
  high_end_cents: ranged ? cash + 300_000n : undefined,
});
const forecast = (over: Partial<CashForecastView> = {}): CashForecastView => ({
  cash_today_cents: 4_000_000n,
  weeks: Array.from({ length: 13 }, (_, i) => week(i, 4_000_000n + BigInt(i - 8) * 100_000n * BigInt(i < 9 ? 1 : -1))),
  with_budget: true,
  range_months: 10,
  floor_cents: 3_500_000n,
  under_floor_week: 8,
  lowest_cents: 3_200_000n,
  lowest_week: 0,
  ...over,
});

function show(f: CashForecastView, onFloor?: (c: bigint | undefined) => Promise<unknown>) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ForecastScreen f={f} onFloor={onFloor} />
    </QueryClientProvider>,
  );
}

test("known-only cash adds known money in and out week by week", () => {
  const ends = knownOnly(forecast());
  expect(ends[0]).toBe(3_900_000n);
  expect(ends[12]).toBe(2_700_000n);
});

test("names the week the low case goes under the floor and highlights it", () => {
  show(forecast());
  expect(screen.getByText("under the floor in week 9")).toBeTruthy();
  expect(screen.getByText(/the last 10 months/)).toBeTruthy();
  expect(screen.getByText(/^W9 ·/)).toBeTruthy();
  fireEvent.click(screen.getByText("Show all 13 weeks"));
  expect(screen.getByText(/^W13 ·/)).toBeTruthy();
});

test("without a budget it falls back to bills and invoices and says so", () => {
  show(forecast({ with_budget: false, under_floor_week: undefined, range_months: 0 }));
  expect(screen.getByText(/No approved budget covers these weeks/)).toBeTruthy();
  expect(screen.queryByText("From budget")).toBeNull();
  expect((screen.getByText("With budgets") as HTMLButtonElement).disabled).toBe(true);
});

test("the owner sets the floor", async () => {
  const onFloor = vi.fn().mockResolvedValue(null);
  show(forecast(), onFloor);
  fireEvent.change(screen.getByLabelText(/Warn me below/), { target: { value: "25,000" } });
  fireEvent.click(screen.getByText("Save floor"));
  await waitFor(() => expect(onFloor).toHaveBeenCalledWith(2_500_000n));
});
