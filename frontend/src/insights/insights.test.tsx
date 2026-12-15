import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api } from "../api/organization";
import { InsightKind, type InsightMonth, type InsightsView, type RoiView } from "../bindings/organization/organization";
import { InsightsScreen, Roi, Trends } from "../pages/InsightsPage";
import { axisDollars, change, changeText, compounded, paybackText, roiPercent, short, trendOption, trendSentence, window } from "./figures";

vi.mock("../charts/EChart", () => ({ EChart: ({ label }: { label: string }) => <div role="img" aria-label={label} /> }));

const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

/** 48 months ending Dec 2026: 2023 empty, 2024 to 2025 imported, 2026 from the books. */
function months(): InsightMonth[] {
  const out: InsightMonth[] = [];
  for (let y = 2023; y <= 2026; y++)
    for (let m = 1; m <= 12; m++) {
      const has = y >= 2024 && !(y === 2026 && m === 12);
      const rev = has ? BigInt(100_000 + (y - 2024) * 10_000) : 0n;
      out.push({ period: y * 100 + m, revenue_cents: rev, expense_cents: has ? 60_000n : 0n, labor_cents: has ? 40_000n : 0n, imported: has && y < 2026 });
    }
  return out;
}

const roi = (over: Partial<RoiView> = {}): RoiView => ({
  kind: InsightKind.Location,
  id: 1n,
  name: "Location 1",
  since: 202501,
  invested_cents: 500_000n,
  returned_cents: 1_580_000n,
  paid_back: 202601,
  curve: [
    { period: 202501, invested_cents: 0n, returned_cents: 40_000n },
    { period: 202601, invested_cents: 500_000n, returned_cents: 580_000n },
  ],
  ...over,
});

function view(): InsightsView {
  return {
    to_period: 202612,
    months: months(),
    years: [
      { year: 2024, months: 12, revenue_cents: 1_200_000n, profit_cents: 480_000n, labor_cents: 480_000n, customers: 300n, staff: 6n },
      { year: 2025, months: 12, revenue_cents: 1_320_000n, profit_cents: 600_000n, labor_cents: 480_000n, customers: 340n, staff: 7n },
      { year: 2026, months: 11, revenue_cents: 1_320_000n, profit_cents: 660_000n, labor_cents: 440_000n, customers: undefined, staff: 8n },
    ],
    run_rate: {
      revenue_cents: 1_440_000n,
      profit_cents: 720_000n,
      trailing12_revenue_cents: 1_430_000n,
      trailing12_profit_cents: 710_000n,
      prior12_revenue_cents: 1_310_000n,
      prior12_profit_cents: 590_000n,
      cash_cents: 900_000n,
      loans_owed_cents: 2_500_000n,
    },
    growth: [
      { kind: InsightKind.Location, id: 1n, name: "Location 1", last12_cents: 1_100_000n, prior12_cents: 1_000_000n },
      { kind: InsightKind.Location, id: 2n, name: "Location 2", last12_cents: 90_000n, prior12_cents: 0n },
      { kind: InsightKind.BusinessLine, id: 7n, name: "Classes", last12_cents: 300_000n, prior12_cents: 200_000n },
    ],
    roi: [roi(), roi({ kind: InsightKind.BusinessLine, id: 7n, name: "Classes", invested_cents: 0n, returned_cents: 300_000n, paid_back: undefined })],
  };
}

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

test("figures read plainly", () => {
  expect(short(318_000_000n)).toBe("$3.18M");
  expect(short(54_800_000n)).toBe("$548k");
  expect(short(250_000n)).toBe("$2.5k");
  expect(short(-95_000n)).toBe("-$950");
  expect(change(110n, 100n)).toBeCloseTo(10);
  expect(change(5n, 0n)).toBeNull();
  expect(changeText(90n, 100n)).toBe("▼ 10%");
  expect(changeText(5n, 0n)).toBe("New");
  expect(compounded(view().years)).toBeCloseTo(10, 5);
  expect(compounded(view().years.slice(2))).toBeNull();
});

test("the trend window compares with the same months a year earlier and shades imported months", () => {
  const ms = months();
  const { shown, before } = window(ms, 1);
  expect(shown[0].period).toBe(202601);
  expect(before[0].period).toBe(202501);
  const opt = trendOption(ms, 2) as { series: { markArea?: { data: { xAxis: string }[][] } }[] };
  const area = opt.series[0].markArea!.data;
  expect(area).toEqual([[{ xAxis: "Jan 2025" }, { xAxis: "Dec 2025" }]]);
  expect(trendSentence(ms, 2)).toMatch(/12 months come from the past-years upload/);
  expect(trendSentence(ms, 1)).toMatch(/up 0% on the same months a year earlier|up \d+%/);
});

test("ROI and payback", () => {
  expect(roiPercent(roi())).toBeCloseTo(216);
  expect(paybackText(roi())).toBe("Paid back in month 13");
  expect(paybackText(roi({ paid_back: undefined }))).toBe("Not yet");
  expect(paybackText(roi({ invested_cents: 0n }))).toBe("No investment recorded");
});

test("Trends shows KPIs, year over year and growth by location or line", () => {
  render(<Trends data={view()} />);
  expect(screen.getByText("Revenue, last 12 months").parentElement).toHaveTextContent("$14k");
  expect(screen.getByText("▲ 9% vs prior 12 months")).toBeInTheDocument();
  expect(screen.getByText("(11 mo)")).toBeInTheDocument();
  expect(screen.getByText("Location 2").parentElement).toHaveTextContent("New");
  expect(screen.getByText(/Location 1 grew fastest, up 10%/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Business line" }));
  expect(screen.getByText("Classes")).toBeInTheDocument();
  expect(screen.queryByText("Location 2")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "3Y" }));
  expect(screen.getByText("Monthly revenue, last 3 years")).toBeInTheDocument();
});

test("ROI lists locations and lines and opens one", () => {
  render(<Roi data={view()} />);
  expect(screen.getByText("+216%")).toBeInTheDocument();
  expect(screen.getByText("No investment recorded")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Classes" }));
  expect(screen.getByRole("img", { name: /Classes/ })).toBeInTheDocument();
  expect(screen.getByText(/with no investment recorded/)).toBeInTheDocument();
});

test("the screen loads the first place and switches tabs", async () => {
  const insights = vi.fn(async () => okr(view()));
  const api = {
    report_scopes: async () => okr([{ scope: { __kind__: "Organization" as const, Organization: null }, name: "Org" }]),
    insights,
  } as unknown as Api;
  render(wrap(<InsightsScreen api={api} principal="p" />));
  expect(await screen.findByText("Revenue, last 12 months")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("tab", { name: "Run rate" }));
  expect(screen.getByText("Loans owed")).toBeInTheDocument();
  expect(insights).toHaveBeenCalledTimes(1);
});

test("chart axis ticks never repeat a label: cents below a dollar, fractions of k and M (#480)", () => {
  const ticks = [0, 0.2, 0.4, 0.6, 0.8, 1];
  expect(ticks.map(axisDollars)).toEqual(["$0", "$0.20", "$0.40", "$0.60", "$0.80", "$1"]);
  expect(new Set(ticks.map(axisDollars)).size).toBe(ticks.length);
  expect([10_000, 12_500, 15_000].map(axisDollars)).toEqual(["$10k", "$12.5k", "$15k"]);
  expect(axisDollars(1_250_000)).toBe("$1.25M");
  expect(axisDollars(-2_500)).toBe("-$2.5k");
});
