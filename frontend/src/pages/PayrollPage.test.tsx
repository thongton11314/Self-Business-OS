import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { PayPeriodStatus, PayScheduleKind, PayWaitReason, type PayrollDashboardView, type PayrollOverviewView } from "../bindings/organization/organization";
import { hours, PayrollScreen, type PayrollActions } from "./PayrollPage";

const overview: PayrollOverviewView = {
  schedule: { kind: PayScheduleKind.Weekly, anchor_date: "2026-11-02" },
  next_start: "2026-12-07",
  periods: [],
};

const open: PayrollDashboardView = {
  company_id: 10n,
  start: "2026-12-07",
  end: "2026-12-13",
  ended: true,
  lines: [{ person_id: 1n, person_name: "Ann", place_id: 20n, place_name: "Location 1", worked_in: "2026-12-07", regular_minutes: 2400n, overtime_minutes: 300n, tips_cents: 5_000n }],
  carried: [{ person_id: 1n, person_name: "Ann", place_id: 20n, place_name: "Location 1", worked_in: "2026-11-30", regular_minutes: 0n, overtime_minutes: -60n, tips_cents: 0n }],
  waiting: [{ person_id: 2n, person_name: "Ken", place_id: 20n, place_name: "Location 1", week_start: "2026-12-07", reason: PayWaitReason.Submitted }],
};

function show(dash: PayrollDashboardView, canApprove = true, o = overview) {
  const actions: PayrollActions = { setSchedule: vi.fn(async () => {}), approve: vi.fn(async () => {}) };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PayrollScreen overview={o} start={dash.start} onStart={() => {}} dash={dash} canApprove={canApprove} actions={actions} />
    </QueryClientProvider>,
  );
  return actions;
}

test("hours read as hours and minutes, negative for corrections", () => {
  expect(hours(2400n)).toBe("40 h");
  expect(hours(450n)).toBe("7 h 30 m");
  expect(hours(-60n)).toBe("−1 h");
  expect(hours(0n)).toBe("-");
});

test("the period shows lines, carried changes and who waits", () => {
  show(open);
  expect(screen.getByText("Payroll, Dec 7 to Dec 13")).toBeInTheDocument();
  expect(screen.getByText("Changes carried forward")).toBeInTheDocument();
  expect(screen.getByText("−1 h")).toBeInTheDocument();
  expect(screen.getByText(/Timesheet waiting for approval/)).toBeInTheDocument();
});

test("approving waits until waiting people are approved or left out", async () => {
  const a = show(open);
  const approve = screen.getByRole("button", { name: "Approve period" });
  expect(approve).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: "Ken" }));
  expect(approve).toBeEnabled();
  fireEvent.click(approve);
  await waitFor(() => expect(a.approve).toHaveBeenCalledWith("2026-12-07", [2n]));
});

test("HR managers review without approving; approved periods are read-only", () => {
  show({ ...open, waiting: [] }, false);
  expect(screen.queryByRole("button", { name: "Approve period" })).toBeNull();
});

test("an approved period says so", () => {
  show({ ...open, waiting: [], status: PayPeriodStatus.Approved });
  expect(screen.getByText(/Approved\. Next: export/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Approve period" })).toBeNull();
});

test("without a schedule the owner sets one first", async () => {
  const actions: PayrollActions = { setSchedule: vi.fn(async () => {}), approve: vi.fn(async () => {}) };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PayrollScreen overview={{ periods: [] }} onStart={() => {}} canApprove actions={actions} />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText(/How often you pay/), { target: { value: PayScheduleKind.Monthly } });
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() => expect(actions.setSchedule).toHaveBeenCalledWith({ kind: PayScheduleKind.Monthly, anchor_date: undefined }));
});
