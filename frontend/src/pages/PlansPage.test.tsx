import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BudgetStatus, type BudgetVersionsView, type BudgetView } from "../bindings/organization/organization";
import { BudgetGrid, VersionList, defaultYear, spread, type BudgetActions } from "./PlansPage";

const periods = Uint32Array.from({ length: 12 }, (_, i) => 202701 + i);
const twelve = (first: bigint) => BigInt64Array.from({ length: 12 }, (_, i) => (i === 0 ? first : 0n));
const version = (status: BudgetStatus, v = 1) => ({
  id: BigInt(v),
  version: v,
  status,
  note: status === BudgetStatus.Returned ? "Supplies look low" : "",
  updated_by: "mgr",
  updated_at_ns: 1_000n,
  decided_by: undefined,
  decided_at_ns: undefined,
  money_in_cents: 3_800_000n,
  money_out_cents: 950_000n,
});
const budget = (status: BudgetStatus, can_edit: boolean, can_decide = false): BudgetView => ({
  version: version(status),
  unit_id: 5n,
  unit_name: "Westside",
  company_id: 2n,
  year: 2027,
  periods,
  lines: [
    { account_id: 10n, code: "4000", name: "Sales", revenue: true, months: twelve(3_800_000n), last_year: twelve(3_600_000n) },
    { account_id: 20n, code: "6100", name: "Rent", revenue: false, months: twelve(950_000n), last_year: twelve(950_000n) },
  ],
  can_edit,
  can_decide,
});
const actions = (): BudgetActions => ({
  save: vi.fn().mockResolvedValue(null),
  fill: vi.fn().mockResolvedValue(null),
  submit: vi.fn().mockResolvedValue(null),
  decide: vi.fn().mockResolvedValue(null),
});

function show(b: BudgetView, a: BudgetActions) {
  const onChanged = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BudgetGrid budget={b} actions={a} onChanged={onChanged} />
    </QueryClientProvider>,
  );
  return onChanged;
}

test("spreads a yearly amount in whole dollars, the rest in the last month", () => {
  const s = spread(1_000_000n);
  expect(s[0]).toBe(83_300n);
  expect(s[11]).toBe(83_700n);
  expect(s.reduce((a, b) => a + b, 0n)).toBe(1_000_000n);
});

test("opens next year's budget in the last quarter of the fiscal year", () => {
  expect(defaultYear(new Date(2026, 11, 14), 1)).toBe(2027);
  expect(defaultYear(new Date(2026, 4, 14), 1)).toBe(2026);
  expect(defaultYear(new Date(2026, 11, 14), 7)).toBe(2026);
});

test("a draft saves only the changed cells, then sends for approval", async () => {
  const a = actions();
  const changed = show(budget(BudgetStatus.Draft, true), a);
  expect(screen.getByText("Net")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Rent Feb"), { target: { value: "9,500" } });
  fireEvent.click(screen.getByText("Save changes"));
  await waitFor(() => expect(a.save).toHaveBeenCalledWith([{ account_id: 20n, period: 202702, amount_cents: 950_000n }]));
  await waitFor(() => expect(changed).toHaveBeenCalled());
  fireEvent.click(screen.getByText("Send for approval"));
  await waitFor(() => expect(a.submit).toHaveBeenCalled());
});

test("a bad amount is refused before anything is sent", async () => {
  const a = actions();
  show(budget(BudgetStatus.Draft, true), a);
  fireEvent.change(screen.getByLabelText("Sales Mar"), { target: { value: "lots" } });
  fireEvent.click(screen.getByText("Save changes"));
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(a.save).not.toHaveBeenCalled();
});

test("typing a yearly amount spreads it over the months", async () => {
  const a = actions();
  show(budget(BudgetStatus.Draft, true), a);
  const year = screen.getByLabelText("Yearly amount for Rent");
  fireEvent.change(year, { target: { value: "120000" } });
  fireEvent.blur(year);
  expect((screen.getByLabelText("Rent Jun") as HTMLInputElement).value).toBe("10000");
  fireEvent.click(screen.getByText("Save changes"));
  await waitFor(() => expect(a.save).toHaveBeenCalled());
  expect((a.save as ReturnType<typeof vi.fn>).mock.calls[0][0]).toHaveLength(12);
});

test("fills from last year with the chosen change", async () => {
  const a = actions();
  show(budget(BudgetStatus.Returned, true), a);
  expect(screen.getByText(/Supplies look low/)).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Change from last year, in percent"), { target: { value: "5" } });
  fireEvent.click(screen.getByText("Fill from last year"));
  await waitFor(() => expect(a.fill).toHaveBeenCalledWith(5));
});

test("the owner approves or sends back a waiting version; nobody edits it", async () => {
  const a = actions();
  show(budget(BudgetStatus.Submitted, false, true), a);
  expect(screen.queryByText("Save changes")).toBeNull();
  expect(screen.getAllByText("$38,000").length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Note to the person who drafted it"), { target: { value: "Trim supplies" } });
  fireEvent.click(screen.getByText("Send back"));
  await waitFor(() => expect(a.decide).toHaveBeenCalledWith(false, "Trim supplies"));
});

test("an approved version offers a new version to those who draft", () => {
  const list: BudgetVersionsView = { versions: [version(BudgetStatus.Approved)], can_draft: true };
  const onStart = vi.fn();
  render(<VersionList list={list} selected={1n} onPick={vi.fn()} onStart={onStart} starting={false} />);
  fireEvent.click(screen.getByText("Start a new version"));
  expect(onStart).toHaveBeenCalled();
});

test("readers see versions but can't start one", () => {
  const list: BudgetVersionsView = { versions: [], can_draft: false };
  render(<VersionList list={list} onPick={vi.fn()} onStart={vi.fn()} starting={false} />);
  expect(screen.getByText("No budget for this year yet.")).toBeTruthy();
  expect(screen.queryByText("Start a budget")).toBeNull();
});
