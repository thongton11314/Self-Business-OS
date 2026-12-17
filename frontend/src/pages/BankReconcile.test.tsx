import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, type BankAccountView, type BankReconcileWorkView, type BankReconciliationView } from "../bindings/organization/organization";
import { lastMonth, Reconcile, type ReconcileActions } from "./BankReconcile";

const accounts = [{ id: 1n, name: "Operating", archived: false, kind: BankAccountKind.Checking } as BankAccountView];
const base: BankReconciliationView = { bank_account_id: 1n, month: "2026-11", book_end_cents: -5_000n, lines_to_review: 0 };

function show(view: BankReconciliationView, me = "accountant", canPrepare = true) {
  const actions: ReconcileActions = {
    load: vi.fn(async () => view),
    prepare: vi.fn(async () => ({ ...view, statement_end_cents: -5_000n, prepared_by: "accountant" })),
    signOff: vi.fn(async () => ({ ...view, signed_off_by: me })),
  };
  render(<Reconcile accounts={accounts} canPrepare={canPrepare} actions={actions} me={me} />);
  return actions;
}

test("last month is the default", () => {
  expect(lastMonth(new Date(2026, 0, 15))).toBe("2025-12");
});

test("the accountant reconciles to a negative statement balance", async () => {
  const a = show(base);
  expect(await screen.findByText("Not reconciled")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Statement ending balance"), { target: { value: "-50.00" } });
  fireEvent.click(screen.getByRole("button", { name: "Reconcile" }));
  await waitFor(() => expect(a.prepare).toHaveBeenCalledWith(1n, lastMonth(), -5_000n, null));
  expect(await screen.findByText("Prepared by accountant, waiting for sign-off")).toBeInTheDocument();
  // The preparer gets no sign-off button.
  expect(screen.queryByRole("button", { name: /Sign off/ })).toBeNull();
});

test("someone else signs off", async () => {
  const a = show({ ...base, statement_end_cents: -5_000n, prepared_by: "accountant" }, "controller", false);
  fireEvent.click(await screen.findByRole("button", { name: /Sign off/ }));
  await waitFor(() => expect(a.signOff).toHaveBeenCalledWith(1n, lastMonth()));
  expect(await screen.findByText("Signed off by controller")).toBeInTheDocument();
  expect(screen.queryByLabelText("Statement ending balance")).toBeNull();
});

test("Reconcile waits for an ending balance and says so", async () => {
  show(base);
  await screen.findByText("Not reconciled");
  expect(screen.getByRole("combobox", { name: "Month" })).toHaveValue(lastMonth());
  const go = screen.getByRole("button", { name: "Reconcile" });
  expect(go).toBeDisabled();
  expect(screen.getByText("Enter the ending balance to reconcile")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Statement ending balance"), { target: { value: "1200.00" } });
  expect(go).toBeEnabled();
});

function workbench(over: Partial<BankReconcileWorkView> = {}): BankReconcileWorkView {
  return {
    month: { ...base, book_end_cents: 100_000n, outstanding_cents: -20_000n },
    items: [
      { journal_id: 7n, label: "Deposit Square", date: "2026-11-03", amount_cents: 80_000n, by_line: true, ticked: false },
      { journal_id: 8n, label: "Rent", date: "2026-11-28", amount_cents: -20_000n, by_line: false, ticked: false, check_number: 1042n },
    ],
    reasons: [],
    changes: [],
    ...over,
  };
}

function showWork(w: BankReconcileWorkView) {
  const ticked = workbench({ month: { ...w.month, outstanding_cents: 0n }, items: w.items.map((i) => ({ ...i, ticked: true })) });
  const actions: ReconcileActions = {
    load: vi.fn(async () => w.month),
    prepare: vi.fn(async () => ({ ...w.month, statement_end_cents: 100_000n, prepared_by: "accountant" })),
    signOff: vi.fn(async () => w.month),
    work: vi.fn(async () => w),
    tick: vi.fn(async () => ticked),
  };
  render(<Reconcile accounts={accounts} canPrepare actions={actions} me="accountant" />);
  return actions;
}

test("feed lines tick themselves and a check waits for the owner's tick", async () => {
  const a = showWork(workbench());
  const feed = await screen.findByRole("checkbox", { name: "On the statement: Deposit Square" });
  expect(feed).toBeChecked();
  expect(feed).toBeDisabled();
  const check = screen.getByRole("checkbox", { name: "On the statement: Rent" });
  expect(check).not.toBeChecked();
  expect(screen.getByText("Check 1042 · Rent")).toBeInTheDocument();
  expect(screen.getByText("1 of 2 ticked")).toBeInTheDocument();
  fireEvent.click(check);
  await waitFor(() => expect(a.tick).toHaveBeenCalledWith(1n, lastMonth(), 8n, true));
  expect(await screen.findByText("2 of 2 ticked")).toBeInTheDocument();
});

test("the difference must reach zero before Reconcile", async () => {
  showWork(workbench());
  await screen.findByText("1 of 2 ticked");
  // Books cleared = 1,000.00 - (-200.00) = 1,200.00
  fireEvent.change(screen.getByLabelText("Statement ending balance"), { target: { value: "1000.00" } });
  expect(screen.getByRole("button", { name: "Reconcile" })).toBeDisabled();
  expect(screen.getAllByText("Must reach $0.00 to sign off").length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Statement ending balance"), { target: { value: "1200.00" } });
  expect(screen.getByRole("button", { name: "Reconcile" })).toBeEnabled();
  expect(screen.getByText("It agrees. You can sign off.")).toBeInTheDocument();
});

test("it says why it's off and what changed since last month", async () => {
  showWork(
    workbench({
      reasons: [{ __kind__: "NotInBooks", NotInBooks: { line_id: 3n, date: "2026-11-30", description: "MONTHLY FEE", amount_cents: -1_500n } }],
      previous: "2026-10",
      changes: [{ journal_id: 9n, label: "Late bill", date: "2026-10-20", amount_cents: -4_000n, who: "owner", at_ns: 1_700_000_000_000_000_000n }],
    }),
  );
  await screen.findByText("1 of 2 ticked");
  fireEvent.change(screen.getByLabelText("Statement ending balance"), { target: { value: "1185.00" } });
  expect(screen.getByText(/A line on the statement isn't in the books/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "File it in the inbox" })).toHaveAttribute("href", "/bank?tab=inbox");
  expect(screen.getByText(/Changed since/)).toBeInTheDocument();
  expect(screen.getByText(/Late bill, dated/)).toBeInTheDocument();
});
