import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, type BankAccountView, type BankReconciliationView } from "../bindings/organization/organization";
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
