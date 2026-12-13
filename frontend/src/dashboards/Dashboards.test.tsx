import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { MeasureKey, NodeKindKey, RoleKey, type DashboardDataView, type NodeView, type WidgetDataView } from "../bindings/organization/organization";
import { Editor, MAX_WIDGETS } from "./DashboardBuilder";
import { BoardBody, FilterBar, fromPeriod, toPeriod } from "./DashboardsPage";
import { fmt, toCsv } from "./format";

function wrap(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const vals = (...v: number[]) => BigInt64Array.from(v.map(BigInt));

const profit: WidgetDataView = {
  widget: "profit_by_location",
  title: "Profit by location",
  chart: "hbars",
  measure: MeasureKey.Percent,
  series: ["Margin", "Last period"],
  finding: "Portland leads with a 40.0% margin in December 2026.",
  period: 202612,
  wide: false,
  rows: [{ label: "Portland", node_id: 5n, values: vals(4000, 3500), status: 0 }],
};
const health: WidgetDataView = {
  ...profit,
  widget: "location_health",
  title: "Location health",
  chart: "tiles",
  finding: "All 1 on track.",
  rows: [{ label: "Portland", node_id: 5n, values: vals(4000, 2000), status: 1 }],
};

test("values read by what they measure and CSV is safe for spreadsheets", () => {
  expect(fmt(123_456n, MeasureKey.Money)).toBe("$1,234.56");
  expect(fmt(90n, MeasureKey.Minutes)).toBe("1.5 h");
  expect(fmt(1_250n, MeasureKey.Percent)).toBe("12.5%");
  expect(toCsv({ ...profit, rows: [{ label: "=cmd()", values: vals(1, 2), status: 0 }] })).toBe('"","Margin (basis points)","Last period (basis points)"\r\n"\'=cmd()",1,2\r\n');
  expect(toPeriod("2026-12")).toBe(202612);
  expect(fromPeriod(202601)).toBe("2026-01");
});

test("each widget leads with its finding, has a table view, and a tile narrows the dashboard", async () => {
  const onPick = vi.fn();
  const view: DashboardDataView = {
    dashboard: { id: 0n, template: "owner", name: "Owner", roles: [RoleKey.Owner], allow_personal: false, widgets: [] },
    hidden: [],
    added: [],
    widgets: [profit, health],
  };
  wrap(<BoardBody api={{} as never} which={{ __kind__: "Template", Template: "owner" }} view={view} onPick={onPick} />);
  const w = await screen.findByRole("article", { name: "Profit by location" });
  expect(w).toHaveTextContent("Portland leads with a 40.0% margin");
  fireEvent.click(within(w).getByRole("button", { name: "Show table" }));
  expect(within(w).getByRole("rowheader", { name: "Portland" })).toBeInTheDocument();
  expect(within(w).getByText("35.0%")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Portland, on track" }));
  expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ node_id: 5n }));
  expect(screen.queryByText("Change my view")).not.toBeInTheDocument();
});

test("the filter bar picks a location within the chosen company", async () => {
  const nodes: NodeView[] = [
    { id: 2n, kind: NodeKindKey.LegalEntity, name: "Pho Co", time_zone: "UTC", archived: false },
    { id: 3n, kind: NodeKindKey.LegalEntity, name: "Bakery Co", time_zone: "UTC", archived: false },
    { id: 5n, kind: NodeKindKey.Location, name: "Portland", legal_entity_id: 2n, time_zone: "UTC", archived: false },
    { id: 6n, kind: NodeKindKey.Location, name: "Salem", legal_entity_id: 3n, time_zone: "UTC", archived: false },
  ];
  const onChange = vi.fn();
  wrap(<FilterBar nodes={nodes} filter={{ company_id: 2n }} onChange={onChange} />);
  const loc = await screen.findByLabelText("Location");
  expect(
    within(loc)
      .getAllByRole("option")
      .map((o) => o.textContent),
  ).toEqual(["All", "Portland"]);
  fireEvent.change(loc, { target: { value: "5" } });
  expect(onChange).toHaveBeenCalledWith({ company_id: 2n, location_id: 5n });
});

test("the builder adds, orders and saves widgets for roles, up to the limit", async () => {
  const save_dashboard = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: 7n }));
  const library = [
    { key: "cash_today", title: "Cash today", chart: "number", measure: MeasureKey.Money, series: ["Cash"] },
    { key: "headcount", title: "Headcount", chart: "line", measure: MeasureKey.Count, series: ["Staff"] },
  ];
  const onDone = vi.fn();
  wrap(<Editor api={{ save_dashboard } as never} library={library} onDone={onDone} start={{ id: 0n, name: "", roles: [], allow_personal: true, widgets: [] }} />);
  fireEvent.change(await screen.findByLabelText("Name"), { target: { value: "Floor" } });
  fireEvent.click(screen.getByLabelText("Location manager"));
  fireEvent.change(screen.getByLabelText("Add a widget"), { target: { value: "headcount" } });
  fireEvent.change(screen.getByLabelText("Add a widget"), { target: { value: "cash_today" } });
  fireEvent.click(screen.getByRole("button", { name: "Move Cash today up" }));
  fireEvent.click(screen.getByRole("button", { name: "Save dashboard" }));
  await waitFor(() =>
    expect(save_dashboard).toHaveBeenCalledWith({
      id: 0n,
      name: "Floor",
      roles: [RoleKey.LocationManager],
      allow_personal: true,
      widgets: [
        { widget: "cash_today", wide: false },
        { widget: "headcount", wide: false },
      ],
    }),
  );
  await waitFor(() => expect(onDone).toHaveBeenCalled());
});

test("a full dashboard can't take another widget", async () => {
  const library = [{ key: "headcount", title: "Headcount", chart: "line", measure: MeasureKey.Count, series: ["Staff"] }];
  const widgets = Array.from({ length: MAX_WIDGETS }, (_, i) => ({ widget: `w${i}`, wide: false }));
  wrap(<Editor api={{} as never} library={library} onDone={() => {}} start={{ id: 4n, name: "Big", roles: [], allow_personal: true, widgets }} />);
  expect(await screen.findByLabelText("Add a widget")).toBeDisabled();
  expect(screen.getByText(/This dashboard is full/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Remove dashboard" })).toBeInTheDocument();
});
