import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { CashReceiptStatus, PayMethod, type CashReceiptView, type PersonPayMethodView } from "../bindings/organization/organization";
import { cashCents, CashReceiptList, methodText, PayMethodsScreen } from "./CashPay";

const wrap = (n: ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{n}</QueryClientProvider>);

const ann: PersonPayMethodView = { person_id: 1n, person_name: "Ann", method: PayMethod.Deposit, cash_cents: 0n, pending: undefined };
const bo: PersonPayMethodView = {
  person_id: 2n,
  person_name: "Bo",
  method: PayMethod.Deposit,
  cash_cents: 0n,
  pending: { method: PayMethod.Split, cash_cents: 20_000n, effective_ns: 1_765_000_000_000_000_000n, by: "hr" },
};

test("amounts and method text", () => {
  expect(cashCents("200")).toBe(20_000n);
  expect(cashCents("150.5")).toBe(15_050n);
  expect(cashCents("0")).toBeUndefined();
  expect(cashCents("10000.01")).toBeUndefined();
  expect(methodText(PayMethod.Split, 20_000n)).toBe("$200.00 cash, rest by deposit");
});

test("HR changes how someone is paid and cancels a waiting change", async () => {
  const onSet = vi.fn(async () => 1n);
  const onCancel = vi.fn(async () => {});
  wrap(<PayMethodsScreen methods={[ann, bo]} onSet={onSet} onCancel={onCancel} />);
  expect(screen.getByText(/Changes to \$200.00 cash, rest by deposit on/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel the change for Bo" }));
  await waitFor(() => expect(onCancel).toHaveBeenCalledWith(2n));
  fireEvent.click(screen.getByRole("button", { name: "Change how Ann is paid" }));
  fireEvent.change(screen.getByLabelText("Paid by"), { target: { value: PayMethod.Split } });
  const save = screen.getByRole("button", { name: "Save" });
  expect(save).toBeDisabled();
  fireEvent.change(screen.getByLabelText(/Cash each payroll/), { target: { value: "150" } });
  fireEvent.click(save);
  await waitFor(() => expect(onSet).toHaveBeenCalledWith(1n, PayMethod.Split, 15_000n));
});

const receipt = (over: Partial<CashReceiptView> = {}): CashReceiptView => ({
  id: 7n,
  import_id: 1n,
  company_id: 10n,
  company_name: "Nail Spa",
  person_id: 2n,
  person_name: "Bo",
  location_name: "Location 1",
  period_start: "2026-12-07",
  period_end: "2026-12-13",
  pay_date: "2026-12-16",
  amount_cents: 30_000n,
  status: CashReceiptStatus.Pending,
  signed_at_ns: undefined,
  on_paper: false,
  void_reason: undefined,
  ...over,
});

test("the person signs a waiting receipt; signed and void ones have no button", async () => {
  const onSign = vi.fn(async () => {});
  wrap(<CashReceiptList receipts={[receipt(), receipt({ id: 8n, status: CashReceiptStatus.Void, void_reason: "replaced by a corrected register" })]} onSign={onSign} />);
  expect(screen.getAllByRole("button")).toHaveLength(1);
  expect(screen.getByText(/Void \(replaced by a corrected register\)/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "I received this cash" }));
  await waitFor(() => expect(onSign).toHaveBeenCalledWith(7n));
});

test("the owner records a paper signature", async () => {
  const onPaper = vi.fn(async () => {});
  wrap(<CashReceiptList receipts={[receipt()]} showName onPaper={onPaper} />);
  fireEvent.click(screen.getByRole("button", { name: "Bo signed on paper" }));
  await waitFor(() => expect(onPaper).toHaveBeenCalledWith(7n));
});
