import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Principal } from "@icp-sdk/core/principal";
import { AccountTypeKey, CloseCheckState, JournalStatus, CloseItem, NodeKindKey, PeriodStatus, ReopenStatus, type CloseCheckView, type PeriodView } from "../bindings/organization/organization";
import { AccountsTab, JournalsTab, PeriodDetail, TrialBalanceTab, type JournalActions, type PeriodActions } from "./BooksTabs";
import { JournalForm } from "./JournalForm";

const accounts = [
  { id: 1n, legal_entity_id: 9n, code: "1000", name: "Operating bank account", archived: false, account_type: AccountTypeKey.Asset, bank: false },
  { id: 2n, legal_entity_id: 9n, code: "6100", name: "Rent", archived: false, account_type: AccountTypeKey.Expense, bank: false },
  { id: 3n, legal_entity_id: 9n, code: "6990", name: "Old", archived: true, account_type: AccountTypeKey.Expense, bank: false },
];
const units = [{ id: 5n, name: "Location 1", kind: NodeKindKey.Location, time_zone: "America/Chicago", archived: false, legal_entity_id: 9n }];

test("an unbalanced entry keeps Save off and shows the difference", async () => {
  const onSave = vi.fn(async () => {});
  render(<JournalForm accounts={accounts} units={units} onSave={onSave} />);
  const save = screen.getByRole("button", { name: /Save and submit/ });
  fireEvent.change(screen.getByLabelText("Line 1 account"), { target: { value: "2" } });
  fireEvent.change(screen.getByLabelText("Line 1 debit"), { target: { value: "1200" } });
  fireEvent.change(screen.getByLabelText("Line 2 account"), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText("Line 2 credit"), { target: { value: "1000" } });
  expect(save).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent("Out of balance by $200.00");
  fireEvent.change(screen.getByLabelText("Line 2 credit"), { target: { value: "1200" } });
  expect(screen.getByRole("status")).toHaveTextContent("Balanced");
  expect(save).toBeEnabled();
  // Archived accounts aren't offered.
  expect(screen.queryByRole("option", { name: "6990 Old" })).not.toBeInTheDocument();
  fireEvent.keyDown(save, { key: "Enter", ctrlKey: true });
  await screen.findAllByLabelText("Line 1 account");
  expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ submit: true, lines: [expect.objectContaining({ debit_cents: 120000n }), expect.objectContaining({ credit_cents: 120000n })] }));
});

test("Alt+L adds a line", () => {
  render(<JournalForm accounts={accounts} units={units} onSave={vi.fn()} />);
  fireEvent.keyDown(screen.getByLabelText("Line 1 memo"), { key: "l", altKey: true });
  expect(screen.getByLabelText("Line 3 account")).toBeInTheDocument();
});

test("accounts hide archived ones until asked and only editors see actions", () => {
  const actions = { add: vi.fn(), rename: vi.fn(), setArchived: vi.fn() };
  const { rerender } = render(<AccountsTab accounts={accounts} canEdit actions={actions} />);
  expect(screen.queryByText(/Old/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Show archived (1)" }));
  expect(screen.getByText(/Old/)).toBeInTheDocument();
  rerender(<AccountsTab accounts={accounts} canEdit={false} actions={actions} />);
  expect(screen.queryByRole("button", { name: "Rename" })).not.toBeInTheDocument();
});

test("the trial balance totals debits and credits", () => {
  render(
    <TrialBalanceTab
      accounts={accounts}
      rows={[
        { account_id: 1n, debit_cents: 0n, credit_cents: 50000n },
        { account_id: 2n, debit_cents: 50000n, credit_cents: 0n },
      ]}
    />,
  );
  expect(screen.getByTestId("tb-debit")).toHaveTextContent("$500.00");
  expect(screen.getByTestId("tb-credit")).toHaveTextContent("$500.00");
});

const someone = Principal.fromText("aaaaa-aa");
const period = (p: Partial<PeriodView> = {}): PeriodView => ({
  period: 202611,
  status: PeriodStatus.Open,
  checks_done: 0,
  checks_total: 3,
  waiting_journals: 0,
  reopens: [],
  ...p,
});
const checks = (state?: CloseCheckState): CloseCheckView[] => Object.values(CloseItem).map((item) => ({ unit_id: 5n, unit_name: "Location 1", item, state, note: "" }));
const actions = (): PeriodActions => ({
  check: vi.fn(async () => {}),
  softClose: vi.fn(async () => {}),
  undoSoftClose: vi.fn(async () => {}),
  hardClose: vi.fn(async () => {}),
  requestReopen: vi.fn(async () => {}),
  decideReopen: vi.fn(async () => {}),
  cancelReopen: vi.fn(async () => {}),
});

test("the soft close waits for the checklist", async () => {
  const a = actions();
  const { rerender } = render(<PeriodDetail period={period()} checklist={checks()} rights={{ close: true, signOff: false, reopen: false }} actions={a} nowNs={0n} />);
  expect(screen.getByRole("button", { name: "Soft close Nov 2026" })).toBeDisabled();
  fireEvent.click(screen.getByLabelText("Location 1: Drawers closed"));
  expect(a.check).toHaveBeenCalledWith(5n, CloseItem.DrawersClosed, CloseCheckState.Done, "");
  rerender(<PeriodDetail period={period()} checklist={checks(CloseCheckState.Done)} rights={{ close: true, signOff: false, reopen: false }} actions={a} nowNs={0n} />);
  await waitFor(() => expect(screen.getByRole("button", { name: "Soft close Nov 2026" })).toBeEnabled());
  fireEvent.click(screen.getByRole("button", { name: "Soft close Nov 2026" }));
  expect(a.softClose).toHaveBeenCalled();
});

test("an accountant asks the owner to reopen; the owner approves", () => {
  const a = actions();
  const closed = period({ status: PeriodStatus.HardClosed });
  const { rerender } = render(<PeriodDetail period={closed} checklist={checks(CloseCheckState.Done)} rights={{ close: true, signOff: false, reopen: false }} actions={a} nowNs={0n} />);
  fireEvent.change(screen.getByLabelText("Reason to reopen"), { target: { value: "missed a bill" } });
  fireEvent.click(screen.getByRole("button", { name: "Ask the owner to reopen" }));
  expect(a.requestReopen).toHaveBeenCalledWith("missed a bill");
  const asked = period({
    status: PeriodStatus.HardClosed,
    reopens: [{ id: 7n, period: 202611, reason: "missed a bill", requested_by: someone, requested_at_ns: 0n, status: ReopenStatus.Requested }],
  });
  rerender(<PeriodDetail period={asked} checklist={checks(CloseCheckState.Done)} rights={{ close: false, signOff: true, reopen: true }} actions={a} nowNs={0n} />);
  expect(screen.queryByLabelText("Reason to reopen")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(a.decideReopen).toHaveBeenCalledWith(7n, true);
});

test("a journal's total and status are separate cells, the status a chip (#510)", () => {
  const j = {
    id: 7n,
    status: JournalStatus.Posted,
    legal_entity_id: 9n,
    reviews: [],
    period: 202609,
    entry_date: "2026-09-09",
    memo: "Rent",
    created_by: Principal.anonymous(),
    lines: [],
    total_cents: 156249n,
  };
  render(<JournalsTab journals={[j]} accounts={accounts} units={units} me="" canApprove={false} canDraft={false} actions={{} as JournalActions} hasMore={false} />);
  const cells = screen.getAllByRole("cell");
  expect(cells[3]).toHaveTextContent(/^\$1,562\.49$/);
  expect(cells[4].querySelector(".rounded-full")).toHaveTextContent("Posted");
});
