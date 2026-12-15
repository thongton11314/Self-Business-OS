import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import {
  PayPeriodStatus,
  PayrollImportStatus,
  PayrollLayout,
  PayScheduleKind,
  PayWaitReason,
  TimeOffKind,
  type PayrollDashboardView,
  type PayrollImportView,
  type PayrollOverviewView,
} from "../bindings/organization/organization";
import { hours, PayrollScreen, timeOffMinutes, type PayrollActions } from "./PayrollPage";
import { loadVietnamese, setLanguage } from "../i18n";

const posted: PayrollImportView = {
  id: 3n,
  period_start: "2026-12-07",
  period_end: "2026-12-13",
  status: PayrollImportStatus.Draft,
  file_name: "register.csv",
  imported_by: "owner",
  imported_at_ns: 1n,
  replaces_posted_import_id: undefined,
  corrects_import_id: undefined,
  pay_date: undefined,
  journal_id: undefined,
  people: [
    {
      person_id: 1n,
      person_name: "Ann",
      provider_id: "G-1",
      gross_cents: 100_000n,
      cash_tips_cents: 5_000n,
      paycheck_tips_cents: 0n,
      reimbursement_cents: 0n,
      employee_taxes_cents: 15_000n,
      deductions_cents: 0n,
      employer_taxes_cents: 8_000n,
      net_cents: 80_000n,
      cash_pay_cents: 20_000n,
      minutes: 2640n,
      approved_minutes: 2700n,
    },
  ],
  differences: [{ __kind__: "Hours", Hours: { person_id: 1n, person_name: "Ann", register_minutes: 2640n, approved_minutes: 2700n } }],
  totals: { gross_cents: 100_000n, employee_taxes_cents: 15_000n, deductions_cents: 0n, employer_taxes_cents: 8_000n, net_cents: 80_000n, cash_pay_cents: 20_000n },
};

function mk(): PayrollActions {
  return {
    setSchedule: vi.fn(async () => {}),
    approve: vi.fn(async () => {}),
    people: vi.fn(async () => [{ person_id: 1n, person_name: "Ann", provider_id: undefined, work_state: undefined }]),
    setProviderId: vi.fn(async () => {}),
    exportFile: vi.fn(async () => ({ file_name: "gusto.csv", content: "x", rows: 1n })),
    submitted: vi.fn(async () => {}),
    registerImport: vi.fn(async () => null),
    importRegister: vi.fn(async () => posted),
    postRegister: vi.fn(async () => 7n),
    save: vi.fn(),
  };
}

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
  time_off: [],
};

function show(dash: PayrollDashboardView, canApprove = true, o = overview, actions = mk()) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PayrollScreen overview={o} start={dash.start} onStart={() => {}} dash={dash} canApprove={canApprove} actions={actions} today="2026-12-16" />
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
  const actions = mk();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PayrollScreen overview={{ periods: [] }} onStart={() => {}} canApprove actions={actions} />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText(/How often you pay/), { target: { value: PayScheduleKind.Monthly } });
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() => expect(actions.setSchedule).toHaveBeenCalledWith({ kind: PayScheduleKind.Monthly, anchor_date: undefined }));
});

test("an approved period exports once everyone has a provider ID", async () => {
  const a = show({ ...open, waiting: [], status: PayPeriodStatus.Approved });
  const download = await screen.findByRole("button", { name: "Download file" });
  expect(download).toBeDisabled();
  fireEvent.change(await screen.findByLabelText("Provider employee ID for Ann"), { target: { value: "E17" } });
  (a.people as ReturnType<typeof vi.fn>).mockResolvedValue([{ person_id: 1n, person_name: "Ann", provider_id: "E17", work_state: "WA" }]);
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.setProviderId).toHaveBeenCalledWith(1n, "E17"));
  expect(await screen.findByText("Works in WA")).toBeInTheDocument();
  await waitFor(() => expect(screen.getByRole("button", { name: "Download file" })).toBeEnabled());
  fireEvent.click(screen.getByRole("radio", { name: /Any provider/ }));
  fireEvent.click(screen.getByRole("button", { name: "Download file" }));
  await waitFor(() => expect(a.exportFile).toHaveBeenCalledWith("2026-12-07", PayrollLayout.Neutral));
  expect(a.save).toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "I've submitted payroll" }));
  await waitFor(() => expect(a.submitted).toHaveBeenCalledWith("2026-12-07"));
});

test("HR managers don't see the export step", () => {
  show({ ...open, waiting: [], status: PayPeriodStatus.Approved }, false);
  expect(screen.queryByRole("button", { name: "Download file" })).toBeNull();
});

const register = [
  "Employee ID,Employee,Gross Earnings,Employee Taxes,Employee Deductions,Employer Taxes,Net Pay,Cash Tips,Paid in cash,Hours",
  'G-1,Ann,"$1,000.00",150.00,0,80.00,800.00,50.00,200.00,44',
  "Totals,,1000.00,150.00,0,80.00,800.00,50.00,200.00,44",
  "",
].join("\n");

test("the owner imports the register, sees the differences and posts it", async () => {
  const a = mk();
  show({ ...open, waiting: [], status: PayPeriodStatus.Exported }, true, overview, a);
  const input = await screen.findByLabelText(/Register file/);
  fireEvent.change(input, { target: { files: [new File([register], "register.csv", { type: "text/csv" })] } });
  expect(await screen.findByText(/1 person, 1 totals or blank rows skipped/)).toBeInTheDocument();
  expect((screen.getByRole("combobox", { name: "Gross pay" }) as HTMLSelectElement).value).toBe("Gross Earnings");
  (a.registerImport as ReturnType<typeof vi.fn>).mockResolvedValue(posted);
  fireEvent.click(screen.getByRole("button", { name: "Check register" }));
  await waitFor(() => expect(a.importRegister).toHaveBeenCalled(), { timeout: 5000 });
  const [start, name, sha, rows] = (a.importRegister as ReturnType<typeof vi.fn>).mock.calls[0];
  expect([start, name, sha.length]).toEqual(["2026-12-07", "register.csv", 64]);
  expect(rows[0]).toMatchObject({ provider_id: "G-1", gross_cents: 100_000n, employee_taxes_cents: 15_000n, net_cents: 80_000n, cash_tips_cents: 5_000n, cash_pay_cents: 20_000n, minutes: 2640n });
  expect(await screen.findByText(/the register has 44 h, approved 45 h/)).toBeInTheDocument();
  expect(screen.getAllByText("$200.00")).toHaveLength(2); // Ann's cash part and the total
  fireEvent.click(screen.getByRole("button", { name: "Post to the books" }));
  await waitFor(() => expect(a.postRegister).toHaveBeenCalledWith("2026-12-07", "2026-12-16"), { timeout: 5000 });
}, 20_000); // hashes the file and renders twice: slow on busy CI runners

test("a posted register shows as posted; a corrected one offers to replace it", async () => {
  const a = mk();
  (a.registerImport as ReturnType<typeof vi.fn>).mockResolvedValue({ ...posted, status: PayrollImportStatus.Draft, replaces_posted_import_id: 2n, corrects_import_id: 2n, differences: [] });
  show({ ...open, waiting: [], status: PayPeriodStatus.Exported }, true, overview, a);
  expect(await screen.findByRole("button", { name: "Replace the posted payroll" })).toBeInTheDocument();
  expect(screen.getByText(/Everyone matches/)).toBeInTheDocument();
  expect(screen.getByText(/a corrected register/)).toBeInTheDocument();
});

test("HR managers read the register but can't import or post", async () => {
  const a = mk();
  (a.registerImport as ReturnType<typeof vi.fn>).mockResolvedValue({ ...posted, status: PayrollImportStatus.Posted, pay_date: "2026-12-16", journal_id: 7n });
  show({ ...open, waiting: [], status: PayPeriodStatus.Exported }, false, overview, a);
  expect(await screen.findByText(/posted to the books on/)).toBeInTheDocument();
  expect(screen.queryByLabelText(/Register file/)).toBeNull();
  expect(screen.queryByRole("button", { name: /Post to the books/ })).toBeNull();
});

test("time off reads as typed hours", () => {
  expect(timeOffMinutes("8")).toBe(480);
  expect(timeOffMinutes("7.5")).toBe(450);
  expect(timeOffMinutes("0.1")).toBeUndefined();
  expect(timeOffMinutes("201")).toBeUndefined();
  expect(timeOffMinutes("abc")).toBeUndefined();
});

test("the owner or HR adds and removes time off in an open period", async () => {
  const actions = { ...mk(), addTimeOff: vi.fn(async () => {}), removeTimeOff: vi.fn(async () => {}) };
  const dash = {
    ...open,
    time_off: [{ id: 5n, person_id: 1n, person_name: "Ann", kind: TimeOffKind.Sick, minutes: 240, note: "", created_by: "x", created_at_ns: 0n }],
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PayrollScreen overview={overview} start={dash.start} onStart={() => {}} dash={dash} canApprove={false} actions={actions} people={[{ id: 3n, name: "Mai" }]} today="2026-12-16" />
    </QueryClientProvider>,
  );
  const section = screen.getByRole("region", { name: "Time off" });
  expect(within(section).getAllByText("4 h").length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Remove sick for Ann" }));
  await waitFor(() => expect(actions.removeTimeOff).toHaveBeenCalledWith(5n));
  const add = screen.getByRole("button", { name: "Add time off" });
  expect(add).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Person"), { target: { value: "3" } });
  fireEvent.change(screen.getByLabelText("Hours"), { target: { value: "8" } });
  fireEvent.change(screen.getByLabelText(/Note/), { target: { value: "Trip" } });
  fireEvent.click(add);
  await waitFor(() => expect(actions.addTimeOff).toHaveBeenCalledWith("2026-12-07", 3n, TimeOffKind.Vacation, 480, "Trip"));
});

test("time off in an approved period is read-only", () => {
  show({
    ...open,
    status: PayPeriodStatus.Approved,
    time_off: [{ id: 5n, person_id: 1n, person_name: "Ann", kind: TimeOffKind.Holiday, minutes: 480, note: "", created_by: "x", created_at_ns: 0n }],
  });
  expect(screen.getByText("Holiday")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Add time off" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Remove/ })).not.toBeInTheDocument();
});

test("the payroll period reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show(open);
    expect(screen.getByText("Thay đổi chuyển sang")).toBeInTheDocument();
    expect(screen.getByText(/Bảng chấm công đang chờ duyệt/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Duyệt kỳ lương" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
