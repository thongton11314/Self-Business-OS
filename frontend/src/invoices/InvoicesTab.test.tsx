import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api, PublicApi } from "../api/organization";
import { BillingMethod, CreditStatus, InvoiceDelivery, InvoiceStatus, NodeKindKey, type ClientView, type InvoiceView, type PublicInvoiceView } from "../bindings/organization/organization";
import { SharedInvoicePage, linkCode } from "../pages/SharedInvoicePage";
import { InvoicesTab, dueGroup, hourlyClients, invoiceTiles, isOverdue, lastWeek, toInvoiceLines } from "./InvoicesTab";
import { lineAmount, parseQty, qtyText } from "./math";

const company = { id: 9n, name: "Company A", kind: NodeKindKey.LegalEntity, time_zone: "America/Chicago", archived: false };
const units = [{ id: 5n, name: "Location 1", kind: NodeKindKey.Location, time_zone: "America/Chicago", archived: false, legal_entity_id: 9n }];
const client: ClientView = {
  id: 3n,
  legal_entity_id: 9n,
  name: "Acme Studio",
  email: "",
  billing_method: BillingMethod.Fixed,
  hourly_rate_cents: 0n,
  terms_days: 30,
  delivery: InvoiceDelivery.Link,
  unit_id: 5n,
  business_line_id: undefined,
  archived: false,
};

function invoice(over: Partial<InvoiceView> = {}): InvoiceView {
  return {
    id: 7n,
    legal_entity_id: 9n,
    client_id: 3n,
    client_name: "Acme Studio",
    unit_id: 5n,
    number: undefined,
    status: InvoiceStatus.Draft,
    issue_date: undefined,
    due_date: undefined,
    memo: "",
    total_cents: 120000n,
    paid_cents: 0n,
    credited_cents: 0n,
    balance_cents: 120000n,
    lines: [{ description: "Design work", quantity_milli: 2000n, unit_price_cents: 60000n, amount_cents: 120000n, account_id: 40n }],
    payments: [],
    credits: [],
    has_link: false,
    last_reminded_at_ns: undefined,
    link_ends_at_ns: undefined,
    link_views_ns: new BigUint64Array(),
    ...over,
  };
}

const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

test("quantities and amounts match the canister's rounding", () => {
  expect(parseQty("1.5")).toBe(1500n);
  expect(parseQty("0")).toBeNull();
  expect(parseQty("abc")).toBeNull();
  expect(qtyText(2500n)).toBe("2.5");
  expect(qtyText(1000n)).toBe("1");
  expect(lineAmount(2500n, 3333n)).toBe(8333n);
});

test("typed lines become input, with the first problem named", () => {
  expect(toInvoiceLines([{ description: "", qty: "", price: "" }])).toBe("Add at least one line.");
  expect(toInvoiceLines([{ description: "Work", qty: "x", price: "10" }])).toMatch(/Line 1: enter a quantity/);
  expect(toInvoiceLines([{ description: "Work", qty: "2", price: "10.50" }])).toEqual([{ description: "Work", quantity_milli: 2000n, unit_price_cents: 1050n, account_id: undefined }]);
});

test("overdue means sent, unpaid and past due", () => {
  expect(isOverdue(invoice({ status: InvoiceStatus.Sent, due_date: "2026-12-01" }), "2026-12-02")).toBe(true);
  expect(isOverdue(invoice({ status: InvoiceStatus.Sent, due_date: "2026-12-01" }), "2026-12-01")).toBe(false);
  expect(isOverdue(invoice({ status: InvoiceStatus.Paid, due_date: "2026-12-01" }), "2027-01-01")).toBe(false);
});

test("sending a draft shows the private link once", async () => {
  const send = vi.fn(async () => okr({ number: 1n, journal_id: 11n, emailed: false, link: "https://x.icp0.io/invoice#" + "a".repeat(64) }));
  const api = {
    list_clients: async () => okr([client]),
    list_invoices: async () => okr([invoice()]),
    invoice_aging: async () => okr([]),
    send_invoice: send,
  } as unknown as Api;
  render(wrap(<InvoicesTab api={api} principal="p" company={company} units={units} rights={{ work: true, approveCredits: false }} />));
  // Drafts sit under their own chip (board 148).
  fireEvent.click(await screen.findByRole("button", { name: "Drafts · 1" }));
  fireEvent.click(await screen.findByRole("button", { name: "Draft" }));
  fireEvent.click(screen.getByRole("button", { name: "Send invoice" }));
  await screen.findByText(/Invoice 1 is ready/);
  expect(screen.getByText(/Private link/)).toHaveTextContent("#" + "a".repeat(64));
  expect(send).toHaveBeenCalledWith(expect.objectContaining({ invoice_id: 7n }));
});

test("a sent invoice's link can be replaced or turned off, and shows its views", async () => {
  const sent = invoice({
    status: InvoiceStatus.Sent,
    number: 1n,
    issue_date: "2026-11-01",
    due_date: "2026-12-01",
    has_link: true,
    link_views_ns: new BigUint64Array([1_765_000_000_000_000_000n, 1_764_000_000_000_000_000n]),
  });
  const replace = vi.fn(async () => okr("https://x.icp0.io/invoice#" + "c".repeat(64)));
  const revoke = vi.fn(async () => okr(null));
  const api = {
    list_clients: async () => okr([client]),
    list_invoices: async () => okr([sent]),
    invoice_aging: async () => okr([]),
    replace_invoice_link: replace,
    revoke_invoice_link: revoke,
  } as unknown as Api;
  render(wrap(<InvoicesTab api={api} principal="p" company={company} units={units} rights={{ work: true, approveCredits: false }} />));
  fireEvent.click(await screen.findByRole("button", { name: "#1" }));
  expect(await screen.findByText(/Opened 2 times/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Replace link" }));
  await screen.findByText(/The old one no longer works/);
  expect(replace).toHaveBeenCalledWith(7n, window.location.origin);
  expect(screen.getByText(/Private link \(shown once\)/)).toHaveTextContent("#" + "c".repeat(64));
  fireEvent.click(screen.getByRole("button", { name: "Turn off link" }));
  await screen.findByText("Link turned off.");
  expect(revoke).toHaveBeenCalledWith(7n);
});

test("the owner sees credits waiting and can approve them", async () => {
  const decide = vi.fn(async () => okr(null));
  const waiting = invoice({
    status: InvoiceStatus.Sent,
    number: 4n,
    credits: [{ id: 2n, amount_cents: 70000n, reason: "Scope cut", status: CreditStatus.WaitingOwner, requested_by: "acct" }],
  });
  const api = {
    list_clients: async () => okr([client]),
    list_invoices: async () => okr([waiting]),
    invoice_aging: async () => okr([]),
    decide_invoice_credit: decide,
  } as unknown as Api;
  render(wrap(<InvoicesTab api={api} principal="p" company={company} units={units} rights={{ work: false, approveCredits: true }} />));
  expect(await screen.findByText(/\$700.00 on invoice 4 to Acme Studio: Scope cut/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "New invoice" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(expect.objectContaining({ credit_id: 2n, approve: true })));
});

test("the client's link page shows the invoice, and a bad link says so", async () => {
  expect(linkCode("#" + "A".repeat(64))).toBe("a".repeat(64));
  expect(linkCode("#short")).toBeUndefined();
  const shared: PublicInvoiceView = {
    company_name: "Company A",
    client_name: "Acme Studio",
    number: 1n,
    issue_date: "2026-11-01",
    due_date: "2026-12-01",
    memo: "",
    lines: [{ description: "Design work", quantity_milli: 2000n, unit_price_cents: 60000n, amount_cents: 120000n }],
    total_cents: 120000n,
    paid_cents: 50000n,
    credited_cents: 0n,
    paid: false,
  };
  window.location.hash = "#" + "b".repeat(64);
  const api = { open_shared_invoice: vi.fn(async () => okr(shared)) } as unknown as PublicApi;
  render(wrap(<SharedInvoicePage api={api} />));
  expect(await screen.findByText("Invoice 1")).toBeInTheDocument();
  expect(screen.getByText("Amount due").nextSibling).toHaveTextContent("$700.00");
  window.location.hash = "";
});

test("approved time makes a draft for an hourly client", async () => {
  const hourly = { ...client, id: 4n, name: "Hourly Co", billing_method: BillingMethod.Hourly, hourly_rate_cents: 9000n };
  expect(hourlyClients([client, hourly]).map((c) => c.name)).toEqual(["Hourly Co"]);
  expect(lastWeek(new Date(2026, 11, 10))).toEqual(["2026-11-30", "2026-12-06"]);
  const fill = vi.fn(async () => okr(8n));
  const api = {
    list_clients: async () => okr([client, hourly]),
    list_invoices: async () => okr([]),
    invoice_aging: async () => okr([]),
    draft_invoice_from_time: fill,
  } as unknown as Api;
  render(wrap(<InvoicesTab api={api} principal="p" company={company} units={units} rights={{ work: true, approveCredits: false }} />));
  const open = await screen.findByRole("button", { name: "From approved time" });
  await waitFor(() => expect(open).toBeEnabled());
  fireEvent.click(open);
  fireEvent.click(screen.getByRole("button", { name: "Make draft" }));
  await waitFor(() => expect(fill).toHaveBeenCalledWith(4n, expect.any(String), expect.any(String)));
});

test("open invoices group by due date, and the tiles add up what's owed and paid this month (board 148)", () => {
  const sent = (over: Partial<InvoiceView>) => invoice({ status: InvoiceStatus.Sent, number: 1n, balance_cents: 10_000n, total_cents: 10_000n, ...over });
  expect(dueGroup({ due_date: "2026-12-16" }, "2026-12-17")).toBe("overdue");
  expect(dueGroup({ due_date: "2026-12-24" }, "2026-12-17")).toBe("week");
  expect(dueGroup({ due_date: "2026-12-25" }, "2026-12-17")).toBe("later");
  expect(dueGroup({ due_date: undefined }, "2026-12-17")).toBe("later");
  const all = [
    sent({ id: 1n, due_date: "2026-12-09" }),
    sent({ id: 2n, due_date: "2026-12-20", balance_cents: 5_000n }),
    invoice({ id: 3n, total_cents: 9_750n }),
    invoice({ id: 4n, status: InvoiceStatus.Paid, balance_cents: 0n, payments: [{ id: 1n, amount_cents: 6_320n, paid_on: "2026-12-02", journal_id: 1n }] }),
    sent({ id: 5n, due_date: "2026-11-01", payments: [{ id: 2n, amount_cents: 100n, paid_on: "2026-11-30", journal_id: 2n }] }),
  ];
  const t = invoiceTiles(all, "2026-12-17");
  expect(t.overdue).toEqual({ cents: 20_000n, count: 2 });
  expect(t.week).toEqual({ cents: 5_000n, count: 1 });
  expect(t.drafts).toEqual({ cents: 9_750n, count: 1 });
  expect(t.paid).toEqual({ cents: 6_320n, count: 1 });
});
