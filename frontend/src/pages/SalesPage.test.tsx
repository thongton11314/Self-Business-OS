import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  NodeKindKey,
  PosProvider,
  type BusinessLineView,
  type NodeView,
  type PosConnectionsView,
  type PosItemView,
  type SalesDayView,
} from "../bindings/organization/organization";
import { SalesScreen, today, type SalesActions } from "./SalesPage";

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

function show(days: SalesDayView[], items?: PosItemView[], conns: PosConnectionsView = connections) {
  const actions: SalesActions = {
    saveConnection: vi.fn(async () => {}),
    removeConnection: vi.fn(async () => {}),
    squareLocations: vi.fn(async () => [{ id: "SQ-L2", name: "Elm St" }]),
    setItemLine: vi.fn(async () => {}),
  };
  render(<SalesScreen days={days} connections={conns} units={units} lines={lines} items={items} actions={actions} />);
  return actions;
}

test("today is the local date", () => {
  expect(today(new Date(2026, 4, 3, 23, 30))).toBe("2026-05-03");
});

test("the day shows totals, average sale, the deposit to expect and lines", () => {
  show([salesDay()]);
  expect(screen.getByText("Average sale").nextSibling?.textContent).toBe("$42.50");
  expect(screen.getByText("Card deposit to expect").nextSibling?.textContent).toBe("$135.60");
  expect(screen.getByText("Hair")).toBeInTheDocument();
  expect(screen.getByText("Not tagged")).toBeInTheDocument();
  expect(screen.getByText("Posted")).toBeInTheDocument();
  expect(screen.queryByRole("tab", { name: "Point of sale" })).toBeNull();
});

test("a Square problem is shown plainly", () => {
  show([salesDay({ journal_id: undefined })], undefined, { ...connections, square_error: "Square did not accept the token." });
  expect(screen.getByRole("alert")).toHaveTextContent("Square did not accept the token.");
  expect(screen.getByText("Posts after the day closes")).toBeInTheDocument();
});

test("admins pick a Square location and tag menu items", async () => {
  const a = show([], [{ item_key: "ITEM-CUT", name: "Haircut", business_line_id: undefined }]);
  expect(screen.getByText(/No sales for this day yet/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("tab", { name: "Point of sale" }));
  fireEvent.click(screen.getByRole("button", { name: "Load Square locations" }));
  await waitFor(() => expect(screen.getByRole("option", { name: "Square: Elm St" })).toBeInTheDocument());
  fireEvent.change(screen.getByLabelText("Point of sale for Location 1"), { target: { value: "square:SQ-L2" } });
  await waitFor(() =>
    expect(a.saveConnection).toHaveBeenCalledWith({ unit_id: 20n, provider: PosProvider.Square, square_location_id: "SQ-L2", default_business_line_id: undefined }),
  );
  fireEvent.change(screen.getByLabelText("Business line for Haircut"), { target: { value: "7" } });
  await waitFor(() => expect(a.setItemLine).toHaveBeenCalledWith("ITEM-CUT", 7n));
});
