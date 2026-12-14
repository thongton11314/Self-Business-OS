import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, BankCheckStatus, BillStatus, type AccountView, type BankAccountView, type BankCheckView, type BillView, type NodeView } from "../bindings/organization/organization";
import { Checks, parseCents, statusText, type CheckActions } from "./BankChecks";

const accounts = [{ id: 1n, name: "Operating", archived: false, kind: BankAccountKind.Checking } as BankAccountView];
const ledger = [{ id: 30n, code: "6400", name: "Advertising", archived: false, bank: false } as AccountView];
const units = [{ id: 5n, name: "Seattle" } as NodeView];
const check = (over: Partial<BankCheckView>): BankCheckView => ({
  id: 1n,
  bank_account_id: 1n,
  number: 1048n,
  issued_on: "2026-12-12",
  payee: "Ana Ruiz Plumbing",
  amount_cents: 64_000n,
  memo: "",
  pays: { __kind__: "Bill", Bill: 9n },
  journal_id: 77n,
  status: BankCheckStatus.Outstanding,
  stale: false,
  ...over,
});
const bill = { id: 9n, vendor_name: "Ana Ruiz Plumbing", vendor_ref: "A-219", status: BillStatus.Posted, total_cents: 64_000n, paid_cents: 0n, due_date: "2027-01-01" } as BillView;

function show(list: BankCheckView[], canOperate = true) {
  const actions: CheckActions = {
    list: vi.fn(async () => list),
    record: vi.fn(async () => 2n),
    void: vi.fn(async () => 3n),
    openBills: vi.fn(async () => [bill]),
  };
  render(<Checks accounts={accounts} ledgerAccounts={ledger} units={units} canOperate={canOperate} actions={actions} />);
  return actions;
}

test("amounts and statuses read like the mockup", () => {
  expect(parseCents("1,212.5")).toBe(121_250n);
  expect(parseCents("0")).toBeUndefined();
  expect(parseCents("abc")).toBeUndefined();
  expect(statusText(check({ stale: true }))).toBe("Stale, over 180 days");
  expect(statusText(check({ status: BankCheckStatus.Cleared }))).toBe("Cleared");
  expect(statusText(check({ status: BankCheckStatus.Voided, voided_on: "2026-12-14" }))).toBe("Voided 2026-12-14");
});

test("the register lists checks, totals what's outstanding and voids one", async () => {
  const a = show([check({}), check({ id: 2n, number: 1047n, status: BankCheckStatus.Cleared, amount_cents: 21_250n })]);
  expect(await screen.findByText("1 outstanding, $640.00 not yet cleared by the bank.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Void check 1047" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Void check 1048" }));
  await waitFor(() => expect(a.void).toHaveBeenCalledWith(1n, expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/)));
});

test("recording a check for a bill defaults to what's left on it", async () => {
  const a = show([check({})]);
  fireEvent.click(await screen.findByRole("button", { name: "+ Record a check" }));
  expect(screen.getByLabelText("Check number")).toHaveValue("1049");
  await screen.findByRole("option", { name: /Ana Ruiz Plumbing #A-219/ });
  fireEvent.change(screen.getByLabelText("Bill"), { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Record" }));
  await waitFor(() => expect(a.record).toHaveBeenCalledWith(expect.objectContaining({ bank_account_id: 1n, number: 1049n, amount_cents: 64_000n, payee: "", pays: { __kind__: "Bill", Bill: 9n } })));
});

test("a check for something else needs a payee", async () => {
  const a = show([]);
  fireEvent.click(await screen.findByRole("button", { name: "+ Record a check" }));
  fireEvent.change(screen.getByLabelText("Check number"), { target: { value: "7" } });
  fireEvent.change(screen.getByLabelText("Pays"), { target: { value: "account" } });
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "180" } });
  fireEvent.click(screen.getByRole("button", { name: "Record" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Enter the payee");
  fireEvent.change(screen.getByLabelText("Payee"), { target: { value: "Evergreen Florist" } });
  fireEvent.click(screen.getByRole("button", { name: "Record" }));
  await waitFor(() =>
    expect(a.record).toHaveBeenCalledWith(expect.objectContaining({ payee: "Evergreen Florist", amount_cents: 18_000n, pays: { __kind__: "Account", Account: { account_id: 30n, unit_id: 5n } } })),
  );
});

test("readers see no record or void buttons", async () => {
  show([check({})], false);
  expect(await screen.findByText("Ana Ruiz Plumbing")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Record a check|Void/ })).toBeNull();
});
