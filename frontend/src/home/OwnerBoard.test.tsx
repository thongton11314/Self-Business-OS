import { render, screen } from "@testing-library/react";
import { MeasureKey, NodeKindKey, type HomeView, type NodeView, type WidgetDataView } from "../bindings/organization/organization";
import { Kpis, inScope, scopeName } from "./OwnerBoard";

const nodes: NodeView[] = [
  { id: 2n, kind: NodeKindKey.LegalEntity, name: "Lotus Petal Nails & Spa LLC", time_zone: "America/Chicago", archived: false },
  { id: 5n, kind: NodeKindKey.Location, legal_entity_id: 2n, name: "Lotus Petal Frisco", time_zone: "America/Chicago", archived: false },
];
const widget = (key: string, rows: bigint[][]): WidgetDataView => ({
  widget: key,
  title: key,
  finding: "",
  period: 202611,
  measure: MeasureKey.Money,
  chart: "line",
  wide: false,
  series: [],
  rows: rows.map((v, i) => ({ label: String(i), status: 0, values: BigInt64Array.from(v) })),
});
const home: HomeView = {
  today: "2026-12-16",
  needs_you: [],
  alerts: [],
  places: [],
  coming_up: [],
  cash: { total_cents: 99_999_900n, companies: 3 },
  month: { period: 202612, revenue_cents: 1n, expense_cents: 0n, last_revenue_cents: 0n, last_expense_cents: 0n },
};

test("the filter names the place, else the company, else all places", () => {
  expect(scopeName(nodes, { location_id: 5n, company_id: 2n }, "all places")).toBe("Lotus Petal Frisco");
  expect(scopeName(nodes, { company_id: 2n }, "all places")).toBe("Lotus Petal Nails & Spa LLC");
  expect(scopeName(nodes, {}, "all places")).toBe("all places");
});

test("places follow the company and location filter", () => {
  const p = { unit_id: 5n, company_id: 2n };
  expect(inScope({}, p)).toBe(true);
  expect(inScope({ company_id: 2n }, p)).toBe(true);
  expect(inScope({ company_id: 3n }, p)).toBe(false);
  expect(inScope({ location_id: 6n, company_id: 2n }, p)).toBe(false);
});

test("the numbers come from the filtered widgets, not the organization-wide Home", () => {
  render(
    <Kpis
      home={home}
      cash={widget("cash_today", [[17_870_000n], [18_492_040n]])}
      money={widget("revenue_expenses", [
        [8_900_000n, 7_050_000n],
        [9_648_000n, 7_275_015n],
      ])}
      filter={{ company_id: 2n, period: 202611 }}
      period="Nov 2026"
    />,
  );
  expect(screen.getByText("$184,920.40")).toBeInTheDocument();
  expect(screen.getByText("$96,480.00")).toBeInTheDocument();
  expect(screen.getByText("$72,750.15")).toBeInTheDocument();
  expect(screen.getByText("24.6%")).toBeInTheDocument();
  expect(screen.queryByText("$999,999.00")).not.toBeInTheDocument();
  expect(screen.getAllByText("Nov 2026")).toHaveLength(3);
  expect(screen.getByText("Today")).toBeInTheDocument();
});
