// Planning the week (#598, boards 97 to 100): the Add shifts dialog with checks,
// confirmations with Remind, the place's rules, and the person's Confirm card.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import type { ScheduleRulesInput, ScheduleWeekView, ShiftChecksView, ShiftView } from "../bindings/organization/organization";
import { AddShiftsDialog, ConfirmWeek, Confirmations, mondayOf, onFloor, ScheduleRulesCard } from "./WeekPlanner";

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const okv = <T,>(v: T) => vi.fn(async () => ({ __kind__: "Ok", Ok: v }));

const shift = (over: Partial<ShiftView> = {}): ShiftView => ({
  id: 1n,
  place_id: 3n,
  person_id: 7n,
  person_name: "Hannah",
  day: "2026-12-22",
  start_min: 600,
  end_min: 1080,
  start_ns: 10n,
  end_ns: 20n,
  published: true,
  break_min: 30,
  ...over,
});

const week: ScheduleWeekView = {
  place_id: 3n,
  week_start: "2026-12-28",
  time_zone: "America/Chicago",
  people: [{ id: 7n, name: "Hannah", training_late: [], training_expired: false }],
  shifts: [],
  closed: [{ day: "2027-01-01", name: "New Year" }],
  usual_need: Uint16Array.from([2, 2, 2, 2, 3, 3, 0]),
};

const checks = (over: Partial<ShiftChecksView> = {}): ShiftChecksView => ({
  days: Array.from({ length: 15 }, (_, i) => `d${i}`),
  weeks: 5,
  outside_availability: [],
  time_off: [],
  clashes: [],
  closed: [],
  week_min: 1350,
  over_40: [],
  crowded: [],
  ...over,
});

test("the dialog repeats Tue, Thu and Sat until a date, shows the checks and adds 15 drafts", async () => {
  const api = { check_shifts: okv(checks({ outside_availability: ["2026-12-31"] })), add_shifts: okv(Array.from({ length: 15 }, (_, i) => BigInt(i))) };
  const onDone = vi.fn(async () => {});
  const onClose = vi.fn();
  render(<AddShiftsDialog api={api as never} week={week} onDone={onDone} onClose={onClose} />, { wrapper });
  // New Year's Day is marked closed on its weekday.
  expect(screen.getByText("(Closed)")).toBeTruthy();
  for (const d of ["Tue", "Thu", "Sat"]) fireEvent.click(screen.getByLabelText(d));
  fireEvent.change(screen.getByLabelText("Starts"), { target: { value: "10:00" } });
  fireEvent.change(screen.getByLabelText("Ends"), { target: { value: "18:00" } });
  fireEvent.click(screen.getByLabelText("Repeat every week"));
  fireEvent.change(screen.getByLabelText("Until"), { target: { value: "2027-01-31" } });
  await screen.findByText("Adds 15 shifts over 5 weeks");
  expect(screen.getByText("Outside when they can work on 2026-12-31")).toBeTruthy();
  const req = (api.check_shifts.mock.calls.at(-1) as unknown as [Record<string, unknown>])[0];
  expect([...(req.weekdays as Uint8Array)]).toEqual([1, 3, 5]);
  expect(req).toMatchObject({ person_id: 7n, start_min: 600, end_min: 1080, break_min: 30, until: "2027-01-31", week_of: "2026-12-28" });
  // A warning still saves.
  fireEvent.click(screen.getByRole("button", { name: "Save as draft" }));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  expect(api.add_shifts).toHaveBeenCalledWith(expect.anything(), false);
  expect(onDone).toHaveBeenCalled();
});

test("a clash or a closed day blocks saving and names the dates", async () => {
  const api = { check_shifts: okv(checks({ clashes: ["2027-01-07"], closed: ["2027-01-01"] })), add_shifts: vi.fn() };
  render(<AddShiftsDialog api={api as never} week={week} onDone={async () => {}} onClose={() => {}} />, { wrapper });
  fireEvent.click(screen.getByLabelText("Thu"));
  await screen.findByText("They already have a shift on 2027-01-07. Change those first.");
  expect(screen.getByText("The place is closed on 2027-01-01")).toBeTruthy();
  expect((screen.getByRole("button", { name: "Save as draft" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Save and publish" }) as HTMLButtonElement).disabled).toBe(true);
});

test("open shifts have no publish button", () => {
  render(<AddShiftsDialog api={{ check_shifts: vi.fn() } as never} week={week} onDone={async () => {}} onClose={() => {}} />, { wrapper });
  fireEvent.change(screen.getByLabelText("Person"), { target: { value: "open" } });
  expect(screen.queryByRole("button", { name: "Save and publish" })).toBeNull();
});

test("the planner sees who confirmed and reminds the rest, then waits 12 hours", async () => {
  const now = Date.UTC(2026, 11, 16, 15);
  const later = BigInt(now + 12 * 3_600_000) * 1_000_000n;
  const api = {
    schedule_confirmations: vi
      .fn()
      .mockResolvedValueOnce({
        __kind__: "Ok",
        Ok: { week_start: "2026-12-21", people: 2, confirmed: 1, waiting: [{ person_id: 8n, name: "Lily", problem: "I have class until 1" }] },
      })
      .mockResolvedValue({
        __kind__: "Ok",
        Ok: { week_start: "2026-12-21", people: 2, confirmed: 1, waiting: [{ person_id: 8n, name: "Lily", problem: "I have class until 1", remind_from_ns: later }] },
      }),
    remind_to_confirm: okv(null),
  };
  render(<Confirmations api={api as never} place="3" weekStart="2026-12-21" zone="America/Chicago" nowMs={now} />, { wrapper });
  await screen.findByText("Confirmed: 1 of 2");
  expect(screen.getByText("Says: I have class until 1")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Remind Lily" }));
  await screen.findByText("Reminded Lily");
  expect(api.remind_to_confirm).toHaveBeenCalledWith(3n, "2026-12-21", 8n);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Remind Lily" })).toBeNull());
});

const rules: ScheduleRulesInput = {
  open_requests: true,
  any_requests: true,
  swaps_need_ok: true,
  close_hours: 24,
  remind_after_hours: 24,
  usual_need: new Uint16Array(7),
  closed: [],
};

test("managers read the rules; only the owner changes them", async () => {
  const api = { schedule_rules: okv({ rules, can_change: false }) };
  render(<ScheduleRulesCard api={api as never} place="3" />, { wrapper });
  await screen.findByText("Only the owner or a Global Admin can change these.");
  expect(screen.queryByRole("button", { name: "Save rules" })).toBeNull();
  expect(screen.getByLabelText("Staff can ask for any day and time").matches(":disabled")).toBe(true);
});

test("the owner turns off any-time asks, sets a publish reminder and a closed day", async () => {
  const api = { schedule_rules: okv({ rules, can_change: true }), set_schedule_rules: okv(null) };
  render(<ScheduleRulesCard api={api as never} place="3" />, { wrapper });
  await screen.findByText("Scheduling rules");
  fireEvent.click(screen.getByLabelText("Staff can ask for any day and time"));
  fireEvent.change(screen.getByLabelText("Remind me to publish next week on"), { target: { value: "3" } });
  fireEvent.change(screen.getByLabelText("Day"), { target: { value: "2026-12-25" } });
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Christmas" } });
  fireEvent.click(screen.getByRole("button", { name: "Add closed day" }));
  fireEvent.click(screen.getByRole("button", { name: "Save rules" }));
  await screen.findByText("Rules saved");
  const sent = (api.set_schedule_rules.mock.calls[0] as unknown as [bigint, ScheduleRulesInput])[1];
  expect(sent).toMatchObject({ any_requests: false, publish_by_weekday: 3, publish_by_min: 1080, closed: [{ day: "2026-12-25", name: "Christmas" }] });
});

test("the person confirms their week, or says what's wrong", async () => {
  const api = { confirm_my_week: okv(2) };
  const onDone = vi.fn(async () => {});
  const shifts = [shift(), shift({ id: 2n, day: "2026-12-24" }), shift({ id: 3n, day: "2026-12-29", published: true })];
  const { rerender } = render(<ConfirmWeek api={api as never} shifts={shifts} onDone={onDone} />, { wrapper });
  // The earliest unconfirmed week first: 2 shifts, 7.5 h paid each.
  expect(screen.getByText("2 shifts, 15 h paid")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
  await screen.findByText("Confirmed. Thanks!");
  expect(api.confirm_my_week).toHaveBeenCalledWith("2026-12-21", true, null);
  rerender(<ConfirmWeek api={api as never} shifts={shifts.map((s) => (s.id === 3n ? s : { ...s, confirmed_at_ns: 1n }))} onDone={onDone} />);
  fireEvent.click(screen.getByRole("button", { name: "Something's wrong" }));
  fireEvent.change(screen.getByLabelText("What's wrong?"), { target: { value: "I have class until 1" } });
  fireEvent.click(screen.getByRole("button", { name: "Tell my manager" }));
  await screen.findByText("Your manager was told");
  expect(api.confirm_my_week).toHaveBeenLastCalledWith("2026-12-28", false, "I have class until 1");
});

test("weeks start on Monday and the floor row counts people against the usual need", () => {
  expect(mondayOf("2027-01-03")).toBe("2026-12-28");
  expect(mondayOf("2026-12-28")).toBe("2026-12-28");
  const w = { ...week, shifts: [shift({ day: "2026-12-28" }), shift({ id: 2n, person_id: 8n, day: "2026-12-28" }), shift({ id: 3n, day: "2026-12-29" })] };
  const days = Array.from({ length: 7 }, (_, i) => `2026-12-${28 + i}`.replace("2026-12-32", "2027-01-01").replace("2026-12-33", "2027-01-02").replace("2026-12-34", "2027-01-03"));
  expect(onFloor(w, days).slice(0, 2)).toEqual([
    { day: "2026-12-28", people: 2, usual: 2 },
    { day: "2026-12-29", people: 1, usual: 2 },
  ]);
});
