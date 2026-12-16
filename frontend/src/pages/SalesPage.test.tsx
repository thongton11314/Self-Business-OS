import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeKindKey, PosProvider, type BusinessLineView, type NodeView, type PosConnectionsView, type PosItemView, type SalesDayView } from "../bindings/organization/organization";
import { PosSetup, SalesScreen, today, type SalesActions } from "./SalesPage";
import { SalesToday, change, needsYou, periodRanges, totals, type Period } from "./SalesToday";
import { translate } from "../i18n";

const salesDay = (d: Partial<SalesDayView> = {}): SalesDayView => ({
  unit_id: 20n,
  unit_name: "Location 1",
  day: "2026-05-01",
  sales_cents: 17_000n,
  tax_cents: 1_360n,
  tips_cents: 1_000n,
  card_cents: 13_960n,
  cash_cents: 5_400n,
  other_cents: 0n,
  fees_cents: 400n,
  refunds_cents: 0n,
  refund_count: 0,
  visits: 4,
  new_customers: 1,
  by_line: [
    { business_line_id: 7n, net_cents: 12_000n },
    { business_line_id: undefined, net_cents: 5_000n },
  ],
  expected_deposit_cents: 13_560n,
  journal_id: 99n,
  ...d,
});

const lines = [{ id: 7n, name: "Hair", archived: false, planned: false } as BusinessLineView];
const units = [{ id: 20n, name: "Location 1", kind: NodeKindKey.Location, legal_entity_id: 10n, time_zone: "America/Chicago", archived: false } as NodeView];
const connections: PosConnectionsView = {
  connections: [{ unit_id: 20n, unit_name: "Location 1", provider: PosProvider.Square, square_location_id: "SQ-L1", default_business_line_id: undefined, last_posted_day: "2026-05-01" }],
  square_last_read_ns: 1_778_425_200_000_000_000n,
  square_error: undefined,
};

async function inRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  render(<RouterProvider router={createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) })} />);
  await screen.findByRole("heading", { level: 2, name: /./ }, { timeout: 2000 }).catch(() => undefined);
}

const t = (k: Parameters<typeof translate>[1], v?: Record<string, string | number>) => translate("en", k, v);

async function showToday(days: SalesDayView[], compare: SalesDayView[] = [], period: Period = "yesterday", needs = needsYou({ uncounted: [], toReview: [], days, compare }, t)) {
  const onPeriod = vi.fn();
  await inRouter(<SalesToday period={period} onPeriod={onPeriod} ranges={periodRanges(period, new Date(2026, 4, 2))} days={days} compare={compare} lines={lines} needs={needs} />);
  return onPeriod;
}

function setup(items: PosItemView[]) {
  const actions: SalesActions = {
    saveConnection: vi.fn(async () => {}),
    removeConnection: vi.fn(async () => {}),
    squareLocations: vi.fn(async () => [{ id: "SQ-L2", name: "Elm St" }]),
    setItemLine: vi.fn(async () => {}),
  };
  render(<PosSetup connections={connections} units={units} lines={lines} items={items} actions={actions} />);
  return actions;
}

test("today is the local date", () => {
  expect(today(new Date(2026, 4, 3, 23, 30))).toBe("2026-05-03");
});

test("each period compares with a fair one", () => {
  const sat = new Date(2026, 4, 2); // Saturday 2 May 2026
  expect(periodRanges("today", sat)).toEqual({ range: { from: "2026-05-02", to: "2026-05-02" }, compare: { from: "2026-04-25", to: "2026-04-25" } });
  expect(periodRanges("yesterday", sat)).toEqual({ range: { from: "2026-05-01", to: "2026-05-01" }, compare: { from: "2026-04-24", to: "2026-04-24" } });
  expect(periodRanges("week", sat)).toEqual({ range: { from: "2026-04-27", to: "2026-05-02" }, compare: { from: "2026-04-20", to: "2026-04-25" } });
  expect(periodRanges("month", sat)).toEqual({ range: { from: "2026-05-01", to: "2026-05-02" }, compare: { from: "2025-05-01", to: "2025-05-02" } });
  // A leap day compares with 28 February.
  expect(periodRanges("month", new Date(2028, 1, 29)).compare).toEqual({ from: "2027-02-01", to: "2027-02-28" });
});

test("totals add card deposits and cash for the bank, and change needs a base", () => {
  const tt = totals([salesDay(), salesDay({ unit_id: 21n })]);
  expect(tt.sales).toBe(34_000n);
  expect(tt.bank).toBe(2n * (13_560n + 5_400n));
  expect(change(11_200n, 10_000n)).toBe(12);
  expect(change(5n, 0n)).toBeUndefined();
});

test("the headline answers how yesterday went against the same weekday last week", async () => {
  await showToday([salesDay({ sales_cents: 11_200n })], [salesDay({ sales_cents: 10_000n })]);
  expect(screen.getByRole("heading", { name: "Yesterday you sold $112.00" })).toBeInTheDocument();
  expect(screen.getByText("Up 12% on last Friday.")).toBeInTheDocument();
  expect(screen.getByText("$189.60")).toBeInTheDocument(); // card deposit plus cash
  expect(screen.getByText("Hair")).toBeInTheDocument();
  expect(screen.getByText("All clear. Nothing waits on you.")).toBeInTheDocument();
});

test("period chips switch, and with nothing to compare it says so", async () => {
  const onPeriod = await showToday([salesDay()], [], "week");
  expect(screen.getByText("No sales the same days last week to compare with.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "This week" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "This month" }));
  expect(onPeriod).toHaveBeenCalledWith("month");
});

test("details fold away taxes, tips and the books status", async () => {
  await showToday([salesDay({ journal_id: undefined })]);
  expect(screen.queryByText("Tips")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Details for Location 1" }));
  expect(screen.getByText("Tips")).toBeInTheDocument();
  expect(screen.getByText("Posts after the day closes")).toBeInTheDocument();
});

test("needs you lists Square, drawers and unusual refunds, one button each", async () => {
  const days = [salesDay({ refunds_cents: 4_000n, refund_count: 2 })];
  const compare = [salesDay({ refunds_cents: 1_000n })];
  const needs = needsYou(
    { squareError: "Square did not accept the token.", uncounted: [{ unit_name: "Location 1", day: "2026-05-01" }], toReview: [{ unit_name: "Location 1", difference_cents: -1_500n }], days, compare },
    t,
  );
  expect(needs.map((n) => n.id)).toEqual(["square", "count-Location 1-2026-05-01", "review-Location 1", "refunds-20"]);
  expect(needs[2].why).toBe("Over or short by $15.00.");
  // Refunds at three times the comparison or less are not unusual; with none before, $100 is.
  expect(needsYou({ uncounted: [], toReview: [], days: [salesDay({ refunds_cents: 3_000n })], compare }, t)).toEqual([]);
  expect(needsYou({ uncounted: [], toReview: [], days: [salesDay({ refunds_cents: 10_000n })], compare: [] }, t)).toHaveLength(1);
  await showToday(days, compare, "yesterday", needs.slice(3));
  fireEvent.click(screen.getByRole("button", { name: "See refunds" }));
  expect(screen.getByText("$40.00 (2)")).toBeInTheDocument();
  expect(screen.getByText("All clear. Nothing waits on you.")).toBeInTheDocument();
});

test("Sales has no setup tabs any more", () => {
  render(<SalesScreen today={<p>today</p>} customers={<p>customers</p>} />);
  expect(screen.getByRole("tab", { name: "Today" })).toBeInTheDocument();
  expect(screen.queryByRole("tab", { name: "Point of sale" })).toBeNull();
});

test("admins pick a Square location and tag menu items in Settings", async () => {
  const a = setup([{ item_key: "ITEM-CUT", name: "Haircut", business_line_id: undefined }]);
  fireEvent.click(screen.getByRole("button", { name: "Load Square locations" }));
  await waitFor(() => expect(screen.getByRole("option", { name: "Square: Elm St" })).toBeInTheDocument());
  fireEvent.change(screen.getByLabelText("Point of sale for Location 1"), { target: { value: "square:SQ-L2" } });
  await waitFor(() => expect(a.saveConnection).toHaveBeenCalledWith({ unit_id: 20n, provider: PosProvider.Square, square_location_id: "SQ-L2", default_business_line_id: undefined }));
  fireEvent.change(screen.getByLabelText("Business line for Haircut"), { target: { value: "7" } });
  await waitFor(() => expect(a.setItemLine).toHaveBeenCalledWith("ITEM-CUT", 7n));
});
