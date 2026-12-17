import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api } from "../api/organization";
import { AccountTypeKey, BillKind, BillStatus, NodeKindKey, type BillView } from "../bindings/organization/organization";
import { BillsTab, billChip } from "./BillsTab";
import { translate, type MessageKey } from "../i18n";

const company = {
  id: 9n,
  name: "Company A",
  kind: NodeKindKey.LegalEntity,
  time_zone: "America/Chicago",
  archived: false,
};
const units = [
  {
    id: 5n,
    name: "Location 1",
    kind: NodeKindKey.Location,
    time_zone: "America/Chicago",
    archived: false,
    legal_entity_id: 9n,
  },
];
const vendor = {
  id: 3n,
  legal_entity_id: 9n,
  name: "Paper Co",
  terms_days: 30,
  archived: false,
};
const accounts = [
  {
    id: 60n,
    legal_entity_id: 9n,
    code: "6000",
    name: "Supplies",
    archived: false,
    account_type: AccountTypeKey.Expense,
  },
  {
    id: 10n,
    legal_entity_id: 9n,
    code: "1000",
    name: "Bank",
    archived: false,
    account_type: AccountTypeKey.Asset,
  },
];
const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function bill(over: Partial<BillView> = {}): BillView {
  return {
    id: 7n,
    legal_entity_id: 9n,
    vendor_id: 3n,
    vendor_name: "Paper Co",
    vendor_ref: "INV-1",
    kind: BillKind.Bill,
    status: BillStatus.Submitted,
    bill_date: "2026-12-01",
    due_date: "2026-12-31",
    unit_id: 5n,
    total_cents: 12000n,
    paid_cents: 0n,
    lines: [{ account_id: 60n, amount_cents: 12000n }],
    created_by: "p",
    ...over,
  };
}

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

function apiWith(over: Partial<Record<keyof Api, unknown>> = {}) {
  return {
    list_vendors: async () => okr([vendor]),
    list_bills: async (_e: bigint, waiting: boolean) => okr(waiting ? [bill({ duplicate_of: 2n })] : [bill({ status: BillStatus.Posted })]),
    list_accounts: async () => okr(accounts),
    bill_aging: async () => okr([]),
    list_people: async () => okr([]),
    comments: async () => okr([]),
    ...over,
  } as unknown as Api;
}

test("an approver sees the review line, opens the bill and approves it", async () => {
  const approve = vi.fn(async () => okr(11n));
  render(wrap(<BillsTab api={apiWith({ approve_bill: approve })} company={company} units={units} rights={{ enter: false, approve: true, pay: false }} />));
  expect(await screen.findByText("1 bill waits for your approval")).toBeInTheDocument();
  fireEvent.click(await screen.findByRole("button", { name: /Paper Co/ }));
  const panel = await screen.findByRole("dialog", { name: "Bill from Paper Co" });
  expect(panel).toHaveTextContent("Same invoice number as bill 2.");
  fireEvent.click(screen.getByRole("button", { name: "Approve and post" }));
  await waitFor(() => expect(approve).toHaveBeenCalledWith(7n));
});

test("entering a bill sends its lines and location for approval", async () => {
  const create = vi.fn(async () => okr(bill({ status: BillStatus.Draft })));
  const submit = vi.fn(async () => okr(null));
  render(wrap(<BillsTab api={apiWith({ create_bill: create, submit_bill: submit })} company={company} units={units} rights={{ enter: true, approve: false, pay: true }} />));
  fireEvent.click(await screen.findByRole("button", { name: "+ Enter a bill" }));
  await screen.findByRole("option", { name: "6000 Supplies" });
  fireEvent.change(screen.getByLabelText("Account 1"), {
    target: { value: "60" },
  });
  fireEvent.change(screen.getByLabelText("Amount 1"), {
    target: { value: "120.00" },
  });
  fireEvent.change(screen.getByLabelText("Vendor invoice number"), {
    target: { value: "INV-9" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save and send for approval" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(7n));
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({
      vendor_id: 3n,
      unit_id: 5n,
      kind: BillKind.Bill,
      vendor_ref: "INV-9",
      due_date: undefined,
      lines: [{ account_id: 60n, amount_cents: 12000n }],
    }),
    // The request key for a safe retry (#456).
    expect.any(String),
  );
});

test("a repeated vendor invoice number warns before saving, and the due date follows the terms", async () => {
  render(wrap(<BillsTab api={apiWith()} company={company} units={units} rights={{ enter: true, approve: false, pay: true }} />));
  await screen.findByRole("button", { name: /Paper Co/ });
  fireEvent.click(screen.getByRole("button", { name: "+ Enter a bill" }));
  fireEvent.change(await screen.findByLabelText("Bill date"), { target: { value: "2026-12-01" } });
  expect(screen.getByLabelText("Due")).toHaveValue("2026-12-31");
  fireEvent.change(screen.getByLabelText("Vendor invoice number"), { target: { value: "inv-1" } });
  expect(await screen.findByText(/already sent this invoice number \(bill 7/)).toBeInTheDocument();
});

test("a line without an amount is refused before saving", async () => {
  const create = vi.fn();
  render(wrap(<BillsTab api={apiWith({ create_bill: create })} company={company} units={units} rights={{ enter: true, approve: false, pay: false }} />));
  fireEvent.click(await screen.findByRole("button", { name: "+ Enter a bill" }));
  fireEvent.click(screen.getByRole("button", { name: "Save and send for approval" }));
  expect(await screen.findByText("Each line needs an account and an amount.")).toBeInTheDocument();
  expect(create).not.toHaveBeenCalled();
});

test("a posted bill opens in a panel and takes a partial payment on a chosen date", async () => {
  const pay = vi.fn(async () => okr(12n));
  render(wrap(<BillsTab api={apiWith({ record_bill_payment: pay })} company={company} units={units} rights={{ enter: false, approve: false, pay: true }} />));
  fireEvent.click(await screen.findByRole("button", { name: "Paper Co" }));
  await waitFor(() => expect(screen.getByLabelText("Payment amount")).toHaveValue("120.00"));
  fireEvent.change(screen.getByLabelText("Payment amount"), { target: { value: "50" } });
  fireEvent.change(screen.getByLabelText("Paid on"), { target: { value: "2026-12-10" } });
  fireEvent.click(screen.getByRole("button", { name: "Save payment" }));
  await waitFor(() => expect(pay).toHaveBeenCalledWith(7n, "2026-12-10", 5000n, 10n, expect.any(String)));
});

test("ticked bills are paid together, one payment each for what's owed", async () => {
  const pay = vi.fn(async () => okr(12n));
  const two = [bill({ status: BillStatus.Posted }), bill({ id: 8n, status: BillStatus.Posted, total_cents: 3000n, paid_cents: 1000n, vendor_ref: "INV-2" })];
  render(wrap(<BillsTab api={apiWith({ record_bill_payment: pay, list_bills: async () => okr(two) })} company={company} units={units} rights={{ enter: false, approve: false, pay: true }} />));
  const boxes = await screen.findAllByRole("checkbox", { name: "Pick the bill from Paper Co" });
  boxes.forEach((b) => fireEvent.click(b));
  expect(await screen.findByText("2 selected · $140.00")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Pay 2 bills" }));
  await waitFor(() => expect(pay).toHaveBeenCalledTimes(2));
  expect(pay).toHaveBeenCalledWith(7n, expect.any(String), 12000n, 10n, expect.any(String));
  expect(pay).toHaveBeenCalledWith(8n, expect.any(String), 2000n, 10n, expect.any(String));
});

test("a bill's status is a chip that says how late or how soon (#577)", () => {
  const t = (k: string, v?: Record<string, unknown>) => translate("en", k as MessageKey, v as never);
  const bill = { status: BillStatus.Posted, due_date: "2026-12-14", total_cents: 112_626n, paid_cents: 0n };
  const { rerender } = render(billChip(bill, "2026-12-16", t));
  expect(screen.getByText("2 days late")).toBeInTheDocument();
  rerender(billChip({ ...bill, due_date: "2026-12-18" }, "2026-12-16", t));
  expect(screen.getByText("Due in 2 days")).toBeInTheDocument();
  rerender(billChip({ ...bill, paid_cents: 112_626n, status: BillStatus.Paid }, "2026-12-16", t));
  expect(screen.getByText("Paid")).toBeInTheDocument();
});
