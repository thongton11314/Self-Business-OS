import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api } from "../api/organization";
import type { AtRiskContactView, LoyaltyView } from "../bindings/organization/organization";
import { atRiskCsv, cell, LoyaltyPanel, mixSentence, perCustomer, repeatText, share } from "./Loyalty";

vi.mock("../charts/EChart", () => ({ EChart: ({ label }: { label: string }) => <div role="img" aria-label={label} /> }));

const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function view(over: Partial<LoyaltyView> = {}): LoyaltyView {
  return {
    node_id: 3n,
    as_of: "2026-12-13",
    live: false,
    repeat_base: 40,
    repeat_returned: 26,
    repeat_base_prior: 30,
    repeat_returned_prior: 18,
    customers_12m: 120,
    visits_12m: 420,
    orders_12m: 600,
    sales_12m_cents: 3_000_000n,
    customers_all: 150,
    lifetime_cents: 4_500_000n,
    months: [
      { period: 202611, new: 5, returning: 40 },
      { period: 202612, new: 3, returning: 22 },
    ],
    at_risk_total: 1,
    at_risk: [{ customer_id: 7n, first_name: "Anna", last_initial: "S", home_unit_id: 3n, last_visit: "2026-11-03", days_since: 40, usual_gap_days: 14, visits: 12, lifetime_cents: 72_000n }],
    ...over,
  };
}

const contact = (over: Partial<AtRiskContactView> = {}): AtRiskContactView => ({
  customer: view().at_risk[0],
  last_name: "Smith",
  phone: "13125550101",
  email: undefined,
  consent_marketing: false,
  ...over,
});

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

test("measures read plainly", () => {
  expect(share(26, 40)).toBe(65);
  expect(share(1, 0)).toBeNull();
  expect(repeatText(view())).toEqual({ value: "65%", note: "Up 5 points on a year ago" });
  expect(repeatText(view({ repeat_base_prior: 0 })).note).toBe("26 of 40 came back within 90 days");
  expect(repeatText(view({ repeat_base: 0, repeat_returned: 0 })).value).toBe("–");
  expect(perCustomer(4_500_000n, 150)).toBe("$300");
  expect(perCustomer(0n, 0)).toBe("–");
  expect(mixSentence(view().months)).toBe("Over the last 12 months, 8 new customers and 62 returning customer-months.");
  expect(mixSentence([])).toBe("No customer visits in the last 12 months.");
});

test("the export is a safe spreadsheet", () => {
  expect(cell('=HYPERLINK("x")')).toBe('"\'=HYPERLINK(""x"")"');
  expect(cell("-5")).toBe('"\'-5"');
  const csv = atRiskCsv([contact()]);
  const [head, row] = csv.trim().split("\r\n");
  expect(head).toContain('"Last name"');
  expect(row).toBe('"Anna","Smith","13125550101","","No","2026-11-03","40","14","12","$720.00"');
});

test("the panel shows measures and at-risk customers and exports the list", async () => {
  const exportAtRisk = vi.fn(async () => okr([contact()]));
  const api = { customer_loyalty: vi.fn(async () => okr(view())), export_at_risk_customers: exportAtRisk } as unknown as Api;
  const create = vi.fn(() => "blob:x");
  const revoke = vi.fn();
  Object.assign(URL, { createObjectURL: create, revokeObjectURL: revoke });
  render(wrap(<LoyaltyPanel api={api} principal="p" scope={{ __kind__: "Unit", Unit: 3n }} />));
  expect(await screen.findByText("65%")).toBeInTheDocument();
  expect(screen.getByText("3.5")).toBeInTheDocument();
  expect(screen.getByText("Anna S.")).toBeInTheDocument();
  expect(screen.getByText("14 days")).toBeInTheDocument();
  expect(screen.getByRole("img", { name: /8 new customers/ })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Export list" }));
  await waitFor(() => expect(revoke).toHaveBeenCalled());
  expect(exportAtRisk).toHaveBeenCalledWith({ __kind__: "Unit", Unit: 3n });
  expect(screen.getByText("As of Dec 13, 2026. Updated once a day.")).toBeInTheDocument();
});

test("a new location with no history and a person without access", async () => {
  const empty = view({
    live: true,
    repeat_base: 0,
    repeat_returned: 0,
    repeat_base_prior: 0,
    repeat_returned_prior: 0,
    customers_12m: 0,
    visits_12m: 0,
    orders_12m: 0,
    sales_12m_cents: 0n,
    customers_all: 0,
    lifetime_cents: 0n,
    months: [],
    at_risk_total: 0,
    at_risk: [],
  });
  const api = { customer_loyalty: async () => okr(empty), export_at_risk_customers: vi.fn() } as unknown as Api;
  render(wrap(<LoyaltyPanel api={api} scope={{ __kind__: "Organization", Organization: null }} />));
  expect(await screen.findByText("No one at risk.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Export list" })).toBeDisabled();
  expect(screen.getByText("Worked out just now.")).toBeInTheDocument();
});
