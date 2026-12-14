import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, NodeKindKey, PettyCashEntryKind, type BankAccountView, type PettyCashDetailView, type PettyCashFundView } from "../bindings/organization/organization";
import { PettyCash, type PettyCashActions } from "./PettyCash";
import { loadVietnamese, setLanguage } from "../i18n";

const fund: PettyCashFundView = { id: 1n, unit_id: 5n, unit_name: "Seattle", name: "Front desk tin", balance_cents: 16_000n };

function detail(over: Partial<PettyCashDetailView> = {}): PettyCashDetailView {
  return {
    fund,
    entries: [
      { id: 2n, kind: PettyCashEntryKind.Purchase, entry_date: "2026-12-11", amount_cents: -4_000n, description: "Printer paper", account_id: 7n, receipt_file_id: 3n, created_by: "manager" },
      { id: 1n, kind: PettyCashEntryKind.TopUp, entry_date: "2026-12-10", amount_cents: 20_000n, description: "Top-up from Operating", bank_account_id: 4n, created_by: "accountant" },
    ],
    can_purchase: true,
    can_manage: false,
    can_review: false,
    purchase_limit_cents: 5_000n,
    ...over,
  };
}

const bank: BankAccountView = {
  id: 4n,
  legal_entity_id: 2n,
  institution: "",
  kind: BankAccountKind.Checking,
  name: "Operating",
  last4: "1234",
  units: [],
  archived: false,
  new_lines: 0n,
  ledger_account_id: 9n,
};

function show(view: PettyCashDetailView, units = [] as { id: bigint; name: string }[]) {
  const actions: PettyCashActions = {
    fund: vi.fn(async () => view),
    open: vi.fn(async () => 1n),
    categories: vi.fn(async () => [{ account_id: 7n, code: "6200", name: "Supplies" }]),
    bankAccounts: vi.fn(async () => [bank, { ...bank, id: 6n, kind: BankAccountKind.CreditCard, name: "Card" }]),
    upload: vi.fn(async () => 3n),
    purchase: vi.fn(async () => 1n),
    topUp: vi.fn(async () => 1n),
    count: vi.fn(async () => 1n),
    review: vi.fn(async () => 1n),
  };
  render(<PettyCash funds={[fund]} units={units.map((u) => ({ ...u, kind: NodeKindKey.Location, time_zone: "America/Los_Angeles", archived: false }))} actions={actions} />);
  return actions;
}

test("shows the balance and the latest entries", async () => {
  show(detail());
  expect(await screen.findByText("Printer paper (receipt photo)")).toBeInTheDocument();
  expect(screen.getByText("$160.00")).toBeInTheDocument();
  expect(screen.getByText("−$40.00")).toBeInTheDocument();
  expect(screen.getByText("+$200.00")).toBeInTheDocument();
  // A manager doesn't see top-up or count.
  expect(screen.queryByRole("button", { name: "Top up" })).toBeNull();
  expect(screen.queryByLabelText("Count petty cash")).toBeNull();
});

test("a purchase over the limit is stopped before it is sent, and one within it posts", async () => {
  const a = show(detail());
  fireEvent.click(await screen.findByRole("button", { name: "Record a purchase" }));
  await waitFor(() => expect(a.categories).toHaveBeenCalledWith(5n));
  expect(screen.getByText("(up to $50.00)")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Amount ($)"), { target: { value: "60" } });
  fireEvent.click(screen.getByRole("button", { name: "Save purchase" }));
  expect(await screen.findByText("Over your expense limit of $50.00.")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Amount ($)"), { target: { value: "40" } });
  fireEvent.change(screen.getByLabelText("What for"), { target: { value: "Printer paper" } });
  fireEvent.click(screen.getByRole("button", { name: "Save purchase" }));
  expect(await screen.findByText("Take a photo of the receipt.")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Receipt photo"), { target: { files: [new File(["x"], "r.jpg", { type: "image/jpeg" })] } });
  fireEvent.click(screen.getByRole("button", { name: "Save purchase" }));
  await waitFor(() => expect(a.purchase).toHaveBeenCalledWith({ fund_id: 1n, amount_cents: 4_000n, description: "Printer paper", account_id: 7n, receipt_file_id: 3n }));
});

test("an accountant tops up from checking and counts", async () => {
  const a = show(detail({ can_purchase: false, can_manage: true }));
  fireEvent.click(await screen.findByRole("button", { name: "Top up" }));
  expect(await screen.findByRole("option", { name: "Operating ····1234" })).toBeInTheDocument();
  expect(screen.queryByRole("option", { name: /Card/ })).toBeNull();
  fireEvent.change(screen.getByLabelText("Amount ($)"), { target: { value: "100" } });
  fireEvent.click(screen.getByRole("button", { name: "Save top-up" }));
  await waitFor(() => expect(a.topUp).toHaveBeenCalledWith({ fund_id: 1n, amount_cents: 10_000n, bank_account_id: 4n }));
  fireEvent.change(screen.getByLabelText("Counted ($)"), { target: { value: "155" } });
  fireEvent.click(screen.getByRole("button", { name: "Save count" }));
  await waitFor(() => expect(a.count).toHaveBeenCalledWith(1n, 15_500n));
});

test("sets up petty cash at a location without one", async () => {
  const a = show(detail(), [{ id: 8n, name: "Tacoma" }]);
  fireEvent.click(screen.getByRole("button", { name: "Set up" }));
  await waitFor(() => expect(a.open).toHaveBeenCalledWith(8n, "Petty cash tin"));
});

test("a count far off shows as waiting and someone else can accept it", async () => {
  const count = { id: 3n, kind: PettyCashEntryKind.Count, entry_date: "2026-12-12", amount_cents: 0n, pending_cents: -12_000n, description: "Count", created_by: "manager" };
  const view = detail({ can_review: true });
  view.entries = [count, ...view.entries];
  const actions = show(view);
  expect(await screen.findByText(/waiting for review/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Accept count" }));
  await waitFor(() => expect(actions.review).toHaveBeenCalledWith(3n));
});

test("the counter sees the wait but no accept button", async () => {
  const view = detail();
  view.entries = [{ id: 3n, kind: PettyCashEntryKind.Count, entry_date: "2026-12-12", amount_cents: 0n, pending_cents: -12_000n, description: "Count", created_by: "manager" }, ...view.entries];
  show(view);
  expect(await screen.findByText(/waiting for review/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Accept count" })).toBeNull();
});

test("in Vietnamese, petty cash reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show(detail());
    expect(await screen.findByText("Quỹ tiền mặt nhỏ")).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
