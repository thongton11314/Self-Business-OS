// Work schedules (#461, board 59): planning a week, my shifts on Today, and the
// opt-in near-work offer.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { NodeKindKey } from "../bindings/organization/enums";
import type { NodeView, ScheduleWeekView, ShiftView } from "../bindings/organization/organization";
import { addDays, meters, minOf, minText, MyShifts, NearWork, NearWorkSetting, SchedulePlanner } from "./Schedule";
import { pressable } from "../test-utils";

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const nodes: NodeView[] = [
  { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: "UTC", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Austin", parent_id: 1n, time_zone: "America/Chicago", archived: false },
];
const shift = (over: Partial<ShiftView> = {}): ShiftView => ({
  id: 1n,
  place_id: 3n,
  person_id: 7n,
  person_name: "Alex",
  day: "2026-12-21",
  start_min: 540,
  end_min: 1020,
  start_ns: 10n,
  end_ns: 20n,
  published: true,
  break_min: 0,
  ...over,
});

afterEach(() => localStorage.clear());

test("times and dates read and write the way people type them", () => {
  expect(minText(540)).toBe("9:00 AM");
  expect(minText(0)).toBe("12:00 AM");
  expect(minText(1020 + 30)).toBe("5:30 PM");
  expect(minOf("09:30")).toBe(570);
  expect(minOf("24:00")).toBeUndefined();
  expect(minOf("")).toBeUndefined();
  expect(addDays("2026-12-28", 7)).toBe("2027-01-04");
  expect(Math.round(meters(30.2672, -97.7431, 30.2672, -97.7421))).toBeGreaterThan(90);
  expect(meters(30.2672, -97.7431, 30.2672, -97.7421)).toBeLessThan(110);
});

test("a manager adds a shift, sees the draft and publishes the week", async () => {
  const week: ScheduleWeekView = {
    place_id: 3n,
    week_start: "2026-12-21",
    time_zone: "America/Chicago",
    people: [{ id: 7n, name: "Alex", training_late: [], training_expired: false }],
    shifts: [shift({ published: false })],
    closed: [],
    usual_need: new Uint16Array(7),
  };
  const api = {
    schedule_week: vi.fn(async () => ({ __kind__: "Ok", Ok: week })),
    save_shift: vi.fn(async () => ({ __kind__: "Ok", Ok: 2n })),
    publish_schedule: vi.fn(async () => ({ __kind__: "Ok", Ok: 1 })),
    copy_last_week: vi.fn(async () => ({ __kind__: "Ok", Ok: 0 })),
    remove_shift: vi.fn(),
  };
  render(<SchedulePlanner api={api as never} nodes={nodes} />, { wrapper });
  expect(await screen.findByRole("table", { name: "Week of Dec 21, 2026" })).toBeInTheDocument();
  expect(screen.getByRole("row", { name: /Alex/ })).toHaveTextContent("9:00 AM – 5:00 PM (draft, not published)");
  fireEvent.change(screen.getByLabelText("Starts"), { target: { value: "07:00" } });
  fireEvent.change(screen.getByLabelText("Ends"), { target: { value: "15:00" } });
  fireEvent.click(screen.getByRole("button", { name: "Add a shift" }));
  await waitFor(() => expect(api.save_shift).toHaveBeenCalledWith({ id: undefined, place_id: 3n, person_id: 7n, day: "2026-12-21", start_min: 420, end_min: 900, confirm_license: undefined }));
  fireEvent.click(await pressable("Publish to the team (1 new)"));
  await waitFor(() => expect(api.publish_schedule).toHaveBeenCalledWith(3n, "2026-12-21"));
  expect(await screen.findByText("Published 1 shifts; each person was told")).toBeInTheDocument();
});

test("an expired license warns on the shift and asks before scheduling, never blocks (#587)", async () => {
  const week: ScheduleWeekView = {
    place_id: 3n,
    week_start: "2026-12-21",
    time_zone: "America/Chicago",
    people: [{ id: 7n, name: "Alex", training_late: [], training_expired: false }],
    shifts: [shift({ license_warning: "Nail technician (TDLR) license expired on 2026-12-15" })],
    closed: [],
    usual_need: new Uint16Array(7),
  };
  let calls = 0;
  const api = {
    schedule_week: vi.fn(async () => ({ __kind__: "Ok", Ok: week })),
    save_shift: vi.fn(async () =>
      calls++ === 0
        ? { __kind__: "Err", Err: { __kind__: "Invalid", Invalid: "license: Nail technician (TDLR) license expired on 2026-12-15. Confirm to schedule them anyway." } }
        : { __kind__: "Ok", Ok: 2n },
    ),
    publish_schedule: vi.fn(),
    copy_last_week: vi.fn(),
    remove_shift: vi.fn(),
  };
  render(<SchedulePlanner api={api as never} nodes={nodes} />, { wrapper });
  expect(await screen.findByRole("row", { name: /Alex/ })).toHaveTextContent("License: Nail technician (TDLR) license expired on 2026-12-15");
  fireEvent.click(screen.getByRole("button", { name: "Add a shift" }));
  expect(await screen.findByText(/license expired on 2026-12-15\. Schedule them anyway\? They can still clock in\./)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Schedule anyway" }));
  await waitFor(() => expect(api.save_shift).toHaveBeenLastCalledWith(expect.objectContaining({ confirm_license: true })));
});

test("scheduling someone whose training expired asks to confirm first (board 113)", async () => {
  const week: ScheduleWeekView = {
    place_id: 3n,
    week_start: "2026-12-21",
    time_zone: "America/Chicago",
    people: [{ id: 8n, name: "Kim Ngo", training_late: ["Tool cleaning"], training_expired: true }],
    shifts: [],
    closed: [],
    usual_need: new Uint16Array(7),
  };
  const api = {
    schedule_week: vi.fn(async () => ({ __kind__: "Ok", Ok: week })),
    save_shift: vi.fn(async () => ({ __kind__: "Ok", Ok: 2n })),
    publish_schedule: vi.fn(),
    copy_last_week: vi.fn(),
    remove_shift: vi.fn(),
  };
  render(<SchedulePlanner api={api as never} nodes={nodes} />, { wrapper });
  expect(await screen.findByRole("row", { name: /Kim Ngo/ })).toHaveTextContent("Training expired: Tool cleaning");
  fireEvent.click(screen.getByRole("button", { name: "Add a shift" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("They can still clock in. Add the shift anyway?");
  expect(api.save_shift).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Add anyway" }));
  await waitFor(() => expect(api.save_shift).toHaveBeenCalled());
});

test("Today shows the shift now and the one after", () => {
  render(<MyShifts data={{ shifts: [shift(), shift({ id: 2n, day: "2026-12-22" })], pins: [], asks: [] }} nodes={nodes} nowMs={0} />);
  expect(screen.getByRole("region", { name: "My shifts" })).toHaveTextContent("Next shift: 2026-12-21, 9:00 AM – 5:00 PM at Austin");
  expect(screen.getByText("Then: 2026-12-22, 9:00 AM – 5:00 PM")).toBeInTheDocument();
});

test("near work asks to clock in only when turned on and close by", async () => {
  const get = vi.fn((ok: PositionCallback) => ok({ coords: { latitude: 30.2672, longitude: -97.7431 } } as GeolocationPosition));
  Object.defineProperty(navigator, "geolocation", { value: { getCurrentPosition: get }, configurable: true });
  const pins = [{ place_id: 3n, lat_e6: 30_267_300n, lng_e6: -97_743_100n }];
  const clockIn = vi.fn();
  const { unmount } = render(<NearWork pins={pins} clockedIn={false} placeName={() => "Austin"} onClockIn={() => clockIn} />);
  expect(get).not.toHaveBeenCalled();
  unmount();
  render(<NearWorkSetting />);
  fireEvent.click(screen.getByLabelText("Ask me to clock in when I'm at work"));
  render(<NearWork pins={pins} clockedIn={false} placeName={() => "Austin"} onClockIn={() => clockIn} />);
  expect(await screen.findByText("You're at Austin. Clock in?")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  expect(clockIn).toHaveBeenCalled();
});

test("the planner marks days a person can't work and flags shifts outside availability (#597)", async () => {
  // Mon Dec 21 shift 9 to 5; Alex can't work Mondays.
  const week: ScheduleWeekView = {
    place_id: 3n,
    week_start: "2026-12-21",
    time_zone: "America/Chicago",
    people: [{ id: 7n, name: "Alex", training_late: [], training_expired: false }],
    shifts: [shift({ published: true })],
    closed: [],
    usual_need: new Uint16Array(7),
  };
  const off = { __kind__: "Off" as const, Off: null };
  const api = {
    schedule_week: vi.fn(async () => ({ __kind__: "Ok", Ok: week })),
    availability_at: vi.fn(async () => ({ __kind__: "Ok", Ok: [{ person_id: 7n, person_name: "Alex", days: [off, null, null, null, null, null, null] }] })),
    shift_requests_to_approve: vi.fn(async () => ({ __kind__: "Ok", Ok: [] })),
    availability_to_approve: vi.fn(async () => ({ __kind__: "Ok", Ok: [] })),
    open_shifts_at: vi.fn(async () => ({ __kind__: "Ok", Ok: [] })),
  };
  render(<SchedulePlanner api={api as never} nodes={nodes} />, { wrapper });
  expect(await screen.findByText("Can't work")).toBeInTheDocument();
  expect(screen.getByText("Outside availability")).toBeInTheDocument();
});

test("the week shows closed days, confirmations, problems and who's on the floor (#598)", async () => {
  const week: ScheduleWeekView = {
    place_id: 3n,
    week_start: "2026-12-21",
    time_zone: "America/Chicago",
    people: [{ id: 7n, name: "Alex", training_late: [], training_expired: false }],
    shifts: [shift({ confirmed_at_ns: 5n }), shift({ id: 2n, day: "2026-12-22", problem: "Class until 1" })],
    closed: [{ day: "2026-12-25", name: "Christmas" }],
    usual_need: Uint16Array.from([2, 1, 0, 0, 0, 0, 0]),
  };
  const api = {
    schedule_week: vi.fn(async () => ({ __kind__: "Ok", Ok: week })),
    save_shift: vi.fn(async () => ({ __kind__: "Ok", Ok: 1n })),
  };
  render(<SchedulePlanner api={api as never} nodes={nodes} />, { wrapper });
  expect(await screen.findByRole("columnheader", { name: /Closed: Christmas/ })).toBeInTheDocument();
  const row = screen.getByRole("row", { name: /Alex/ });
  expect(row).toHaveTextContent("Confirmed");
  expect(row).toHaveTextContent("Problem: Class until 1");
  expect(screen.getByRole("row", { name: /On the floor/ })).toHaveTextContent("1 of 2");
  // Drag Monday's shift to Wednesday: saved with the same id and times.
  const cells = row.querySelectorAll("td");
  const chip = cells[0].querySelector("[draggable]")!;
  fireEvent.dragStart(chip);
  fireEvent.dragOver(cells[2]);
  fireEvent.drop(cells[2]);
  await waitFor(() => expect(api.save_shift).toHaveBeenCalledWith({ id: 1n, place_id: 3n, person_id: 7n, day: "2026-12-23", start_min: 540, end_min: 1020, confirm_license: undefined }));
  expect(await screen.findByText("Moved; publish to tell them")).toBeInTheDocument();
});
