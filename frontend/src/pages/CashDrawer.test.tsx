import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { CashCloseStatus, type CashCloseView, type CashDayView, type CashDrawerView } from "../bindings/organization/organization";
import { CashDrawers, type CashActions } from "./CashDrawer";

const drawer: CashDrawerView = { id: 1n, unit_id: 5n, unit_name: "Seattle", name: "Front desk drawer", float_cents: 20_000n };
const open: CashDayView = { drawer, day: "2026-12-11", paid_outs: [], can_close: true };

function closed(counted: bigint, status = CashCloseStatus.Closed): CashCloseView {
  return {
    id: 9n,
    drawer_id: 1n,
    unit_id: 5n,
    unit_name: "Seattle",
    day: "2026-12-11",
    float_cents: 20_000n,
    cash_sales_cents: 37_000n,
    cash_refunds_cents: 0n,
    paid_out_cents: 2_400n,
    expected_cents: 54_600n,
    counted_cents: counted,
    difference_cents: counted - 54_600n,
    status,
    closed_by: "manager",
    bag: { id: 412n, amount_cents: counted - 20_000n, deposited: false, cancelled: false },
  };
}

function show(days: CashDayView[], toReview: CashCloseView[] = []) {
  let i = 0;
  const actions: CashActions = {
    day: vi.fn(async () => days[Math.min(i++, days.length - 1)]),
    saveDrawer: vi.fn(async () => 1n),
    categories: vi.fn(async () => [{ account_id: 7n, code: "6200", name: "Supplies" }]),
    upload: vi.fn(async () => 3n),
    addPaidOut: vi.fn(async () => 1n),
    close: vi.fn(async () => closed(54_100n)),
    review: vi.fn(async () => undefined),
    reopen: vi.fn(async () => undefined),
  };
  render(<CashDrawers drawers={[drawer]} units={[]} toReview={toReview} actions={actions} />);
  return actions;
}

test("the count is blind until it is submitted", async () => {
  const a = show([open, { ...open, can_close: false, close: closed(54_100n) }]);
  expect(await screen.findByText("1. Count the cash")).toBeInTheDocument();
  expect(screen.queryByText("Expected in drawer")).toBeNull();
  expect(screen.queryByText("$546.00")).toBeNull();
  fireEvent.change(screen.getByLabelText("Counted ($)"), { target: { value: "541" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit count" }));
  await waitFor(() => expect(a.close).toHaveBeenCalledWith(1n, "2026-12-11", 54_100n, ""));
  expect(await screen.findByText("Expected in drawer")).toBeInTheDocument();
  expect(screen.getByText("$546.00")).toBeInTheDocument();
  expect(screen.getByText("−$5.00")).toBeInTheDocument();
  expect(screen.getByText("Within the $10 allowance. Posted to cash over and short.")).toBeInTheDocument();
  expect(screen.getByText("$341.00")).toBeInTheDocument();
});

test("more than $10 off waits for the owner", async () => {
  show([{ ...open, can_close: false, close: closed(53_100n, CashCloseStatus.Review) }]);
  expect(await screen.findByText("More than $10 off. The owner has a task to review it.")).toBeInTheDocument();
});

test("a paid-out needs a receipt photo", async () => {
  const a = show([open]);
  fireEvent.click(await screen.findByRole("button", { name: "Add a paid-out" }));
  await waitFor(() => expect(a.categories).toHaveBeenCalledWith(5n));
  fireEvent.change(screen.getByLabelText("Amount ($)"), { target: { value: "24" } });
  fireEvent.change(screen.getByLabelText("What for"), { target: { value: "Cleaning supplies" } });
  fireEvent.click(screen.getByRole("button", { name: "Save paid-out" }));
  expect(await screen.findByText("Take a photo of the receipt.")).toBeInTheDocument();
  const file = new File(["x"], "r.jpg", { type: "image/jpeg" });
  fireEvent.change(screen.getByLabelText("Receipt photo"), { target: { files: [file] } });
  fireEvent.click(screen.getByRole("button", { name: "Save paid-out" }));
  await waitFor(() =>
    expect(a.addPaidOut).toHaveBeenCalledWith({ drawer_id: 1n, amount_cents: 2_400n, description: "Cleaning supplies", account_id: 7n, receipt_file_id: 3n }),
  );
});

test("the owner accepts a close that was off", async () => {
  const a = show([{ ...open, can_close: false, close: closed(53_100n, CashCloseStatus.Review) }], [closed(53_100n, CashCloseStatus.Review)]);
  expect(await screen.findByText("Drawers to review")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Your note"), { target: { value: "Talked to the team" } });
  fireEvent.click(screen.getByRole("button", { name: "Accept and post" }));
  await waitFor(() => expect(a.review).toHaveBeenCalledWith(9n, "Talked to the team"));
});
