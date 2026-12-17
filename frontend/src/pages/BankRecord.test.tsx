import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { AccountTypeKey, AskOutcome, BankAccountKind, NodeKindKey, RecordMoneyKind, type AccountView, type BankAccountView, type NodeView } from "../bindings/organization/organization";
import { RecordMoney, type RecordActions } from "./BankRecord";

const bank = (id: bigint, name: string, last4: string, ledger: bigint) =>
  ({ id, legal_entity_id: 10n, name, institution: "Bank", last4, kind: BankAccountKind.Checking, ledger_account_id: ledger, archived: false, units: [], new_lines: 0n }) as BankAccountView;
const accounts = [bank(1n, "Chase operating", "4421", 100n), bank(2n, "Savings", "9000", 101n)];
const ledger = [
  { id: 100n, code: "1000", name: "Operating bank", account_type: AccountTypeKey.Asset, archived: false } as AccountView,
  { id: 101n, code: "1010", name: "Savings bank", account_type: AccountTypeKey.Asset, archived: false } as AccountView,
  { id: 62n, code: "6200", name: "Supplies", account_type: AccountTypeKey.Expense, archived: false } as AccountView,
  { id: 40n, code: "4000", name: "Service revenue", account_type: AccountTypeKey.Revenue, archived: false } as AccountView,
];
const units = [{ id: 20n, name: "Plano", kind: NodeKindKey.Location, legal_entity_id: 10n, archived: false } as NodeView];

function show(extra: Partial<RecordActions> = {}) {
  const actions: RecordActions = {
    preview: vi.fn(async () => [
      { account_id: 62n, label: "6200 Supplies", cents: 21_248n },
      { account_id: 100n, label: "1000 Operating bank", cents: -21_248n },
    ]),
    record: vi.fn(async () => ({ journal_id: 9n, posted: false })),
    ...extra,
  };
  render(<RecordMoney company={10n} accounts={accounts} ledgerAccounts={ledger} units={units} actions={actions} />);
  return actions;
}

test("money out in plain words shows what it records and saves one entry", async () => {
  const a = show();
  fireEvent.change(screen.getByLabelText("Paid to"), { target: { value: "Sally Beauty Supply" } });
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "212.48" } });
  fireEvent.change(screen.getByLabelText("Date"), { target: { value: "2026-12-15" } });
  fireEvent.click(screen.getByRole("button", { name: "Supplies" }));
  expect(screen.getByText("Plain names for the chart of accounts. Supplies is 6200 in the books.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Service revenue" })).toBeNull();
  expect(await screen.findByText("6200 Supplies")).toBeInTheDocument();
  expect(screen.getByText("−$212.48")).toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("Show debits and credits"));
  expect(screen.getByRole("columnheader", { name: "Debit" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(a.record).toHaveBeenCalledWith(
      expect.objectContaining({ kind: RecordMoneyKind.MoneyOut, amount_cents: 21_248n, payee: "Sally Beauty Supply", account_id: 62n, unit_id: 20n, via: { __kind__: "Bank", Bank: 1n } }),
    ),
  );
  expect(await screen.findByText("Saved. It waits for a second person to check it.")).toBeInTheDocument();
});

test("my own pocket and a move between accounts", async () => {
  const a = show();
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "50" } });
  fireEvent.click(screen.getByRole("button", { name: "My own pocket (pay me back)" }));
  fireEvent.click(screen.getByRole("button", { name: "Supplies" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.record).toHaveBeenCalledWith(expect.objectContaining({ via: { __kind__: "Pocket", Pocket: null } })));
  fireEvent.click(screen.getByRole("button", { name: "Move between accounts" }));
  expect(screen.queryByRole("button", { name: "My own pocket (pay me back)" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "1000" } });
  fireEvent.click(within(screen.getByRole("group", { name: "Moved to" })).getByRole("button", { name: "Savings ··9000" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.record).toHaveBeenLastCalledWith(expect.objectContaining({ kind: RecordMoneyKind.Move, to_bank_account_id: 2n, account_id: undefined })));
});

test("a receipt photo fills payee, amount and date", async () => {
  show({
    upload: vi.fn(async () => 77n),
    readReceipt: vi.fn(async () => ({ outcome: AskOutcome.Answered, message: "", vendor: "Sally Beauty", amount_cents: 21_248n, spent_on: "2026-12-15", account_id: 62n, note: "" })),
  });
  fireEvent.change(screen.getByLabelText("Add the receipt"), { target: { files: [new File(["x"], "r.jpg", { type: "image/jpeg" })] } });
  expect(await screen.findByText("Read from the receipt. Check and save.")).toBeInTheDocument();
  expect(screen.getByLabelText("Paid to")).toHaveValue("Sally Beauty");
  expect(screen.getByLabelText("Amount")).toHaveValue("212.48");
  expect(screen.getByRole("button", { name: "Supplies" })).toHaveAttribute("aria-pressed", "true");
});
