import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeKindKey, TimesheetStatus, type NodeView, type TimesheetDetailView, type TimesheetView, type TimesheetWeekView } from "../bindings/organization/organization";
import { nsOf } from "./TimePage";
import { ApproveScreen, MyWeekScreen, minutesText, mondayOf } from "./TimesheetScreens";
import { loadVietnamese, setLanguage } from "../i18n";
import { pressable } from "../test-utils";

const NOW = new Date(2026, 11, 11, 12, 0).getTime(); // Friday, local time
const nodes: NodeView[] = [{ id: 3n, kind: NodeKindKey.Location, name: "North", parent_id: 2n, time_zone: "America/Chicago", archived: false }];
const sheet = (s: Partial<TimesheetView> = {}): TimesheetView => ({
  id: 7n,
  person_id: 1n,
  person_name: "Ann",
  place_id: 3n,
  week_start: "2026-12-07",
  status: TimesheetStatus.Submitted,
  minutes: 2400n,
  overtime_minutes: 0n,
  needs_owner: false,
  ...s,
});
const entry = {
  id: 1n,
  person_id: 1n,
  person_name: "Ann",
  job_id: 10n,
  place_id: 3n,
  started_at_ns: nsOf(NOW - 8 * 3600_000),
  ended_at_ns: nsOf(NOW),
  cash_tips_cents: 0n,
  offline: false,
  forgotten: false,
  check: "NotAsked" as never,
  check_new_device: false,
  has_photo: false,
  auto_closed: false,
};

test("weeks start on Monday", () => {
  expect(mondayOf(NOW)).toBe("2026-12-07");
  expect(mondayOf(NOW, 1)).toBe("2026-11-30");
  expect(mondayOf(new Date(2026, 11, 7, 0, 30).getTime())).toBe("2026-12-07");
  expect(mondayOf(new Date(2026, 11, 13, 23, 0).getTime())).toBe("2026-12-07");
  expect(minutesText(125n)).toBe("2h 05m");
});

test("staff submit their week; an open entry blocks it", async () => {
  const week: TimesheetWeekView = { week_start: "2026-12-07", minutes: 480n, overtime_minutes: 0n, entries: [entry], sheets: [] };
  const onSubmit = vi.fn(async () => {});
  const { rerender } = render(<MyWeekScreen week={week} nodes={nodes} weeksBack={0} onWeek={() => {}} onSubmit={onSubmit} />);
  fireEvent.click(screen.getByRole("button", { name: "Submit this week" }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalled());
  rerender(<MyWeekScreen week={{ ...week, entries: [{ ...entry, ended_at_ns: undefined }] }} nodes={nodes} weeksBack={0} onWeek={() => {}} onSubmit={onSubmit} />);
  expect(screen.getByRole("button", { name: "Submit this week" })).toBeDisabled();
  expect(screen.getByText("Clock out before you submit the week.")).toBeInTheDocument();
});

test("a sent-back week shows the note and can be submitted again", () => {
  const week: TimesheetWeekView = {
    week_start: "2026-12-07",
    minutes: 480n,
    overtime_minutes: 0n,
    entries: [entry],
    sheets: [sheet({ status: TimesheetStatus.SentBack, note: "Tuesday looks short" })],
  };
  render(<MyWeekScreen week={week} nodes={nodes} weeksBack={0} onWeek={() => {}} onSubmit={async () => {}} />);
  expect(screen.getByText("Sent back")).toBeInTheDocument();
  expect(screen.getByText("Note: Tuesday looks short")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Submit this week" })).toBeEnabled();
});

test("managers approve, and sending back needs a note", async () => {
  const d: TimesheetDetailView = { sheet: sheet({ overtime_minutes: 720n, needs_owner: true, minutes: 3120n }), entries: [entry] };
  const onDecide = vi.fn(async () => {});
  render(<ApproveScreen sheets={[d]} nodes={nodes} onDecide={onDecide} />);
  expect(screen.getByText("Over 10h overtime: owner approval")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Say what to fix");
  expect(onDecide).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("Note for Ann"), { target: { value: "Fix Monday" } });
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  await waitFor(() => expect(onDecide).toHaveBeenCalledWith(7n, false, "Fix Monday"));
  fireEvent.click(await pressable("Approve"));
  await waitFor(() => expect(onDecide).toHaveBeenCalledWith(7n, true, "Fix Monday"));
});

test("in Vietnamese, a sent-back week reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    const week: TimesheetWeekView = { week_start: "2026-12-07", minutes: 480n, overtime_minutes: 0n, entries: [entry], sheets: [sheet({ status: TimesheetStatus.SentBack, note: "x" })] };
    render(<MyWeekScreen week={week} nodes={nodes} weeksBack={0} onWeek={() => {}} onSubmit={async () => {}} />);
    expect(screen.getByText("Bị trả lại")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Gửi bảng chấm công tuần này" })).toBeEnabled();
  } finally {
    setLanguage("en");
  }
});
