// When each person can work (#597, board 101).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { AvailabilityStatus } from "../bindings/organization/enums";
import type { AvailabilityDay, AvailabilityView } from "../bindings/organization/organization";
import { AvailabilityChanges, fitsDay, MyAvailability, weekdayOf } from "./Availability";

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const any: AvailabilityDay = { __kind__: "Any", Any: null };
const off: AvailabilityDay = { __kind__: "Off", Off: null };
const nine: AvailabilityDay = { __kind__: "Hours", Hours: { start_min: 540, end_min: 1020 } };
const NOW_MS = Date.UTC(2026, 11, 16, 15);

const version = (over: Partial<AvailabilityView> = {}): AvailabilityView => ({
  id: 4n,
  person_id: 7n,
  person_name: "Sophie Tran",
  effective_from: "2027-01-04",
  days: [nine, nine, nine, off, nine, any, any],
  max_week_min: 1800,
  open_alerts: true,
  status: AvailabilityStatus.Approved,
  waiting_on: [],
  created_at_ns: 1n,
  ...over,
});

test("slots fit a day, including past midnight", () => {
  expect(fitsDay(undefined, 0, 60)).toBe(true);
  expect(fitsDay(off, 540, 600)).toBe(false);
  expect(fitsDay(nine, 540, 1020)).toBe(true);
  expect(fitsDay(nine, 480, 600)).toBe(false);
  const night: AvailabilityDay = { __kind__: "Hours", Hours: { start_min: 1200, end_min: 120 } };
  expect(fitsDay(night, 1320, 60)).toBe(true);
  expect(fitsDay(night, 1320, 180)).toBe(false);
  expect(weekdayOf("2027-01-07")).toBe(3);
});

test("the person sees what is in force and asks for a change from a date", async () => {
  const ask_availability_change = vi.fn(async () => ok(9n));
  const api = {
    my_availability: vi.fn(async () => ok({ in_force: version({ effective_from: "2026-12-01", days: [any, any, any, any, any, any, any], max_week_min: undefined }), upcoming: [] })),
    ask_availability_change,
    cancel_availability: vi.fn(),
    remind_availability: vi.fn(),
  };
  render(<MyAvailability api={api as never} nowMs={NOW_MS} />, { wrapper });
  const section = await screen.findByRole("region", { name: "When I can work" });
  expect(await within(section).findAllByText("Any time")).toHaveLength(7);
  fireEvent.click(within(section).getByRole("button", { name: "Change when I can work" }));
  fireEvent.change(within(section).getByLabelText("Starts on"), { target: { value: "2027-01-04" } });
  fireEvent.change(within(section).getByLabelText("Thursday"), { target: { value: "off" } });
  fireEvent.change(within(section).getByLabelText("Monday"), { target: { value: "hours" } });
  fireEvent.change(within(section).getByLabelText("Monday from"), { target: { value: "10:00" } });
  fireEvent.change(within(section).getByLabelText("Monday to"), { target: { value: "16:00" } });
  fireEvent.change(within(section).getByLabelText("Most hours a week (optional)"), { target: { value: "30" } });
  fireEvent.click(within(section).getByRole("button", { name: "Send for approval" }));
  await waitFor(() => expect(ask_availability_change).toHaveBeenCalled());
  const sent = (ask_availability_change.mock.calls[0] as unknown[])[0] as { effective_from: string; days: AvailabilityDay[]; max_week_min?: number };
  expect(sent.effective_from).toBe("2027-01-04");
  expect(sent.days[0]).toEqual({ __kind__: "Hours", Hours: { start_min: 600, end_min: 960 } });
  expect(sent.days[3]).toEqual(off);
  expect(sent.max_week_min).toBe(1800);
  expect(await screen.findByRole("status")).toHaveTextContent("Sent to your manager");
});

test("a waiting change shows who it waits on, with Remind and Cancel", async () => {
  const remind_availability = vi.fn(async () => ok(2));
  const api = {
    my_availability: vi.fn(async () => ok({ upcoming: [], pending: version({ status: AvailabilityStatus.Pending, waiting_on: ["Tina Vo"] }) })),
    ask_availability_change: vi.fn(),
    cancel_availability: vi.fn(),
    remind_availability,
  };
  render(<MyAvailability api={api as never} nowMs={NOW_MS} />, { wrapper });
  expect(await screen.findByText("Waiting on Tina Vo")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Change when I can work" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Remind" }));
  await waitFor(() => expect(remind_availability).toHaveBeenCalledWith(4n));
});

test("a manager approves a change or sends it back with a reason", async () => {
  const decide_availability = vi.fn(async () => ok(null));
  const api = { availability_to_approve: vi.fn(async () => ok([version({ status: AvailabilityStatus.Pending, note: "Class on Thursdays" })])), decide_availability };
  render(<AvailabilityChanges api={api as never} />, { wrapper });
  expect(await screen.findByText(/^Sophie Tran asks to change when they can work, from/)).toBeInTheDocument();
  expect(screen.getByText("“Class on Thursdays”")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  const send = screen.getByRole("button", { name: "Send back" });
  expect(send).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Why (they'll see this)"), { target: { value: "We need you Thursdays in January" } });
  fireEvent.click(send);
  await waitFor(() => expect(decide_availability).toHaveBeenCalledWith(4n, false, "We need you Thursdays in January"));
});
