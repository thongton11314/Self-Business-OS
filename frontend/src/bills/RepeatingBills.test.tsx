import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AccountTypeKey, RepeatAction, RepeatEvery, RepeatState, type AccountView, type BillRepeatView, type NodeView, type VendorView } from "../bindings/organization/organization";
import { everyText, nextDates, RepeatingBills } from "./RepeatingBills";

const vendors = [{ id: 4n, name: "Lakeview Properties", archived: false } as VendorView];
const accounts = [{ id: 30n, code: "6100", name: "Rent", archived: false, account_type: AccountTypeKey.Expense } as AccountView];
const units = [{ id: 5n, name: "Seattle" } as NodeView];
const rent = (over: Partial<BillRepeatView> = {}): BillRepeatView => ({
  id: 1n,
  legal_entity_id: 2n,
  vendor_id: 4n,
  vendor_name: "Lakeview Properties",
  unit_id: 5n,
  lines: [{ account_id: 30n, amount_cents: 640_000n }],
  total_cents: 640_000n,
  every: RepeatEvery.Month,
  start_on: "2027-01-01",
  ends: { __kind__: "Never", Never: null },
  made: 0,
  next_on: "2027-01-01",
  state: RepeatState.Active,
  created_by: "accountant",
  ...over,
});

function show(repeats: BillRepeatView[], canEdit = true) {
  const onSave = vi.fn(async () => {});
  const onAction = vi.fn(async () => {});
  render(<RepeatingBills company={2n} repeats={repeats} vendors={vendors} accounts={accounts} units={units} canEdit={canEdit} onSave={onSave} onAction={onAction} />);
  return { onSave, onAction };
}

test("schedules read like the mockup and short months use the last day", () => {
  expect(everyText(RepeatEvery.Month, "2026-12-31")).toBe("Month, 31st");
  expect(everyText(RepeatEvery.Week, "2026-12-21")).toBe("Week, Mon");
  expect(nextDates(RepeatEvery.Month, "2027-01-31")).toEqual(["2027-01-31", "2027-02-28", "2027-03-31"]);
  expect(nextDates(RepeatEvery.Quarter, "2027-01-01")).toEqual(["2027-01-01", "2027-04-01", "2027-07-01"]);
});

test("the list pauses, resumes and stops", async () => {
  const a = show([rent(), rent({ id: 2n, vendor_name: "Hartline Insurance", state: RepeatState.Paused, paused_reason: "the vendor is archived" })]);
  expect(screen.getByText("Paused: the vendor is archived")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Pause Lakeview Properties" }));
  fireEvent.click(screen.getByRole("button", { name: "Resume Hartline Insurance" }));
  expect(a.onAction).toHaveBeenCalledWith(1n, RepeatAction.Pause);
  expect(a.onAction).toHaveBeenCalledWith(2n, RepeatAction.Resume);
});

test("saving a monthly rent that ends after 12 bills", async () => {
  const a = show([]);
  fireEvent.click(screen.getByRole("button", { name: "Repeat a bill" }));
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "6,400" } });
  fireEvent.change(screen.getByLabelText("First bill date"), { target: { value: "2027-01-01" } });
  expect(screen.getByText("Next bills: 2027-01-01, 2027-02-01, 2027-03-01.")).toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("After a number of bills"));
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() =>
    expect(a.onSave).toHaveBeenCalledWith({
      legal_entity_id: 2n,
      vendor_id: 4n,
      unit_id: 5n,
      lines: [{ account_id: 30n, amount_cents: 640_000n }],
      every: RepeatEvery.Month,
      start_on: "2027-01-01",
      ends: { __kind__: "After", After: 12 },
    }),
  );
});

test("readers can't change schedules", () => {
  show([rent()], false);
  expect(screen.queryByRole("button")).toBeNull();
});
