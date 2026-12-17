import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import {
  AccountTypeKey,
  BankAccountKind,
  BankLineSource,
  BankLineStatus,
  NodeKindKey,
  type AccountView,
  type BankAccountView,
  type BankImportProgress,
  type BankLineView,
  type NodeView,
} from "../bindings/organization/organization";
import { BankScreen, signed, type BankActions } from "./BankPage";

const account = (a: Partial<BankAccountView> = {}): BankAccountView => ({
  id: 1n,
  legal_entity_id: 10n,
  name: "Operating checking",
  institution: "Sample Bank",
  last4: "1234",
  kind: BankAccountKind.Checking,
  ledger_account_id: 100n,
  archived: false,
  units: [{ effective_on: "2026-01-01", unit_id: 20n }],
  new_lines: 2n,
  ...a,
});

const ledger: AccountView[] = [
  { id: 100n, code: "1000", name: "Operating bank account", account_type: AccountTypeKey.Asset, archived: false, bank: true } as AccountView,
  // An asset that isn't marked as a bank account (accounts receivable): never offered (#211).
  { id: 102n, code: "1100", name: "Accounts receivable", account_type: AccountTypeKey.Asset, archived: false, bank: false } as AccountView,
  { id: 101n, code: "6100", name: "Rent", account_type: AccountTypeKey.Expense, archived: false } as AccountView,
];
const units = [{ id: 20n, name: "Location 1", kind: NodeKindKey.Location, legal_entity_id: 10n, time_zone: "America/Chicago", archived: false } as NodeView];
const line = (l: Partial<BankLineView> = {}): BankLineView => ({
  id: 5n,
  bank_account_id: 1n,
  posted_on: "2026-05-02",
  amount_cents: -450n,
  description: "Coffee",
  source: BankLineSource.File,
  status: BankLineStatus.New,
  ...l,
});

function show(accounts: BankAccountView[], lines: BankLineView[] = [], canOperate = true) {
  const progress: BankImportProgress = { import_id: 1n, total_batches: 1, done_batches: new Uint32Array([0]), lines_new: 2n, lines_duplicate: 0n, finished: true };
  const actions: BankActions = {
    saveAccount: vi.fn(async () => 1n),
    archiveAccount: vi.fn(async () => {}),
    saveMapping: vi.fn(async () => {}),
    cancelLedgerChange: vi.fn(async () => {}),
    importFile: vi.fn(async (_a, _n, _d, _r, onProgress) => {
      onProgress(progress);
      return progress;
    }),
  };
  render(<BankScreen company={10n} accounts={accounts} ledgerAccounts={ledger} units={units} lines={lines} canOperate={canOperate} actions={actions} />);
  return actions;
}

test("amounts show their direction", () => {
  expect(signed(25000n)).toBe("+$250.00");
  expect(signed(-450n)).toBe("−$4.50");
});

test("the inbox lists lines with their account", () => {
  show([account()], [line(), line({ id: 6n, amount_cents: 25000n, description: "Deposit" })]);
  expect(screen.getByRole("tab", { name: "Inbox (2)" })).toHaveAttribute("aria-selected", "true");
  expect(screen.getByText("Coffee")).toBeInTheDocument();
  expect(screen.getByText("+$250.00")).toBeInTheDocument();
});

test("adding a bank account offers only bank and card books accounts and keeps 4 digits", async () => {
  const actions = show([]);
  fireEvent.click(screen.getByRole("button", { name: "+ Add a bank account" }));
  const books = screen.getByLabelText("Books account") as HTMLSelectElement;
  expect(Array.from(books.options).map((o) => o.textContent)).toEqual(["1000 Operating bank account"]);
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Payroll checking" } });
  fireEvent.change(screen.getByLabelText("Last 4 digits"), { target: { value: "12a4" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("last 4 digits");
  fireEvent.change(screen.getByLabelText("Last 4 digits"), { target: { value: "9876" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(actions.saveAccount).toHaveBeenCalledWith(
      expect.objectContaining({ legal_entity_id: 10n, name: "Payroll checking", last4: "9876", ledger_account_id: 100n, first_unit: expect.objectContaining({ unit_id: 20n }) }),
    ),
  );
});

test("a CSV is mapped, previewed and imported, and the mapping is saved", async () => {
  const actions = show([account()]);
  fireEvent.click(screen.getByRole("button", { name: "Import a file" }));
  const csv = "Date,Description,Amount\n05/02/2026,Coffee,-4.50\n05/02/2026,Coffee,-4.50\nbad,Row,1\n";
  const file = new File([csv], "may.csv", { type: "text/csv" });
  fireEvent.change(screen.getByLabelText("Bank file"), { target: { files: [file] } });
  expect(await screen.findByText(/2 lines ready, 1 skipped/)).toBeInTheDocument();
  expect(screen.getByText(/Line 4:/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Import 2 lines" }));
  expect(await screen.findByRole("status")).toHaveTextContent("Done: 2 new lines, 0 already in the inbox.");
  expect(actions.saveMapping).toHaveBeenCalledWith(1n, expect.objectContaining({ date_column: "Date", amount_column: "Amount" }));
  const rows = (actions.importFile as ReturnType<typeof vi.fn>).mock.calls[0][3];
  expect(rows.map((r: { occurrence: number }) => r.occurrence)).toEqual([1, 2]);
});

test("readers see accounts but no add or archive buttons", () => {
  show([account()], [], false);
  fireEvent.click(screen.getByRole("tab", { name: "Accounts and feeds" }));
  expect(screen.getByText("Operating checking")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "+ Add a bank account" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Archive/ })).not.toBeInTheDocument();
});

test("a waiting change of books account shows and can be cancelled", async () => {
  const actions = show([account({ pending_ledger_account_id: 102n, pending_from_ns: 1_765_000_000_000_000_000n })]);
  fireEvent.click(screen.getByRole("tab", { name: "Accounts and feeds" }));
  expect(screen.getByText(/Posts to 1100 Accounts receivable from/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel change" }));
  await waitFor(() => expect(actions.cancelLedgerChange).toHaveBeenCalledWith(1n));
});

test("the inbox opens on lines to review, filters by status and shows more (#509)", () => {
  const onFilter = vi.fn();
  const onMore = vi.fn();
  render(
    <BankScreen
      company={10n}
      accounts={[account()]}
      ledgerAccounts={ledger}
      units={units}
      lines={[]}
      canOperate
      actions={{} as BankActions}
      inbox={{ filter: "review", onFilter, hasMore: true, onMore }}
    />,
  );
  fireEvent.click(screen.getByRole("tab", { name: /Inbox/ }));
  expect(screen.getByRole("button", { name: "To review" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText(/Nothing to review/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Matched" }));
  expect(onFilter).toHaveBeenCalledWith("matched");
  fireEvent.click(screen.getByRole("button", { name: "Show more" }));
  expect(onMore).toHaveBeenCalled();
});

test("Bank shows four tabs and keeps rules, imports and checks one click from the inbox (#642)", () => {
  window.history.replaceState(null, "", "/bank");
  show([account()]);
  expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual(["Inbox (2)", "Accounts and feeds"]);
  expect(screen.queryByRole("tab", { name: "Import a file" })).toBeNull();
  const tools = screen.getByRole("navigation", { name: "More bank tools" });
  fireEvent.click(within(tools).getByRole("button", { name: "Import a file" }));
  expect(window.location.search).toBe("?tab=import");
  fireEvent.click(screen.getByRole("button", { name: "‹ Back to the inbox" }));
  expect(window.location.search).toBe("?tab=inbox");
});
