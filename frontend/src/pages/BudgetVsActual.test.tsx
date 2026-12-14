import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { HealthKey, type BudgetComparisonView } from "../bindings/organization/organization";
import { ComparisonScreen, points, type CompareActions } from "./BudgetVsActual";

const over = {
  unit_id: 5n,
  unit_name: "Westside",
  account_id: 20n,
  account_name: "Supplies",
  period: 202711,
  actual_cents: 354_000n,
  budget_cents: 300_000n,
  text: "Westside is 18% over budget on Supplies in November 2027 ($3,540.00 against $3,000.00)",
  note: "",
  note_by: undefined,
};
const data = (note = ""): BudgetComparisonView => ({
  settings: { over_pct: 10, amber_pts: 5, red_pts: 10 },
  categories: [
    { account_id: 10n, code: "4000", name: "Sales", revenue: true, budget_cents: 1_000_000n, actual_cents: 900_000n, over: false },
    { account_id: 20n, code: "6200", name: "Supplies", revenue: false, budget_cents: 300_000n, actual_cents: 354_000n, over: true },
  ],
  units: [
    { unit_id: 5n, name: "Westside", has_budget: true, budget_profit_cents: 700_000n, actual_profit_cents: 546_000n, margin_gap_bp: -934n, health: HealthKey.Amber },
    { unit_id: 6n, name: "Eastside", has_budget: false, budget_profit_cents: 0n, actual_profit_cents: 0n, margin_gap_bp: undefined, health: undefined },
  ],
  alerts: [{ ...over, note, note_by: note ? "mgr" : undefined }],
});

function show(d: BudgetComparisonView, actions: CompareActions) {
  const changed = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ComparisonScreen data={d} label="Nov 2027" actions={actions} onChanged={changed} />
    </QueryClientProvider>,
  );
  return changed;
}

test("formats margin points", () => {
  expect(points(-934n)).toBe("-9.3 pts");
  expect(points(250n)).toBe("+2.5 pts");
});

test("shows categories with the over mark, places with health, and no-budget places", () => {
  show(data(), { note: vi.fn() });
  expect(screen.getByText("By category · Nov 2027")).toBeTruthy();
  expect(screen.getByText("Over")).toBeTruthy();
  expect(screen.getByText("$3,540 of $3,000")).toBeTruthy();
  expect(screen.getByText("-9.3 pts")).toBeTruthy();
  expect(screen.getByRole("img", { name: /./ })).toBeTruthy();
  expect(screen.getByText("No approved budget")).toBeTruthy();
  expect(screen.queryByText("When to alert")).toBeNull();
});

test("a manager adds a note to an over-budget month", async () => {
  const note = vi.fn().mockResolvedValue(null);
  const changed = show(data(), { note });
  fireEvent.change(screen.getByLabelText(/Note on Westside/), { target: { value: "Holiday restock" } });
  fireEvent.click(screen.getByText("Add note"));
  await waitFor(() => expect(note).toHaveBeenCalledWith(expect.objectContaining({ account_id: 20n }), "Holiday restock"));
  await waitFor(() => expect(changed).toHaveBeenCalled());
});

test("a note already given is shown instead of the form", () => {
  show(data("Holiday restock"), { note: vi.fn() });
  expect(screen.getByText(/Holiday restock \(mgr\)/)).toBeTruthy();
  expect(screen.queryByText("Add note")).toBeNull();
});

test("the owner changes the thresholds", async () => {
  const saveSettings = vi.fn().mockResolvedValue(null);
  show(data(), { note: vi.fn(), saveSettings });
  fireEvent.change(screen.getByLabelText(/passes its monthly budget/), { target: { value: "15" } });
  fireEvent.click(screen.getByText("Save"));
  await waitFor(() => expect(saveSettings).toHaveBeenCalledWith({ over_pct: 15, amber_pts: 5, red_pts: 10 }));
});
