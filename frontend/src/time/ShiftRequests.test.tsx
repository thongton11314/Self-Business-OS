// Shift requests and open shifts (#595, boards 97, 99 and 100).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { ClockCheckMode, NodeKindKey, ShiftRequestStatus } from "../bindings/organization/enums";
import type { NodeView, OpenShiftView, ShiftRequestView } from "../bindings/organization/organization";
import { hours, lengthMin, MyShiftsTab, ShiftRequestsPanel } from "./ShiftRequests";

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const nodes: NodeView[] = [
  { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: "UTC", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Plano", parent_id: 1n, time_zone: "America/Chicago", archived: false },
];
const places = [{ job_id: 9n, place_id: 3n, tag_required: false, check: ClockCheckMode.Off }];
const NOW_MS = Date.UTC(2026, 11, 16, 15);
const nsAt = (ms: number) => BigInt(ms) * 1_000_000n;

const request = (over: Partial<ShiftRequestView> = {}): ShiftRequestView => ({
  id: 5n,
  person_id: 7n,
  person_name: "Mai Pham",
  place_id: 3n,
  place_name: "Plano",
  day: "2026-12-26",
  start_min: 600,
  end_min: 1080,
  start_ns: 1n,
  end_ns: 2n,
  status: ShiftRequestStatus.Pending,
  created_at_ns: 1n,
  waiting_on: ["Tina Vo", "the owner"],
  week_min: 900,
  clash: false,
  outside_availability: false,
  ...over,
});
const open: OpenShiftView = { id: 4n, place_id: 3n, place_name: "Plano", day: "2026-12-23", start_min: 720, end_min: 1200, start_ns: 1n, end_ns: 2n, note: "Nail tech", asked: 0, asked_by_me: false };
const okv = <T,>(v: T) => vi.fn(async () => ({ __kind__: "Ok", Ok: v }));

test("hours and lengths read like the boards", () => {
  expect(lengthMin(600, 1080)).toBe(480);
  expect(lengthMin(1320, 360)).toBe(480);
  expect(hours(1350)).toBe(22.5);
});

test("staff see who a request waits on, remind them, and ask for an open shift", async () => {
  const api = {
    my_schedule: okv({ shifts: [], pins: [], asks: [] }),
    my_shift_requests: okv([request()]),
    my_open_shifts: okv([open]),
    remind_shift_request: okv(2),
    cancel_shift_request: okv(null),
    ask_for_shift: okv(8n),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  const mine = await screen.findByRole("region", { name: "Your requests" });
  expect(await within(mine).findByText("Waiting on Tina Vo, the owner at Plano")).toBeInTheDocument();
  fireEvent.click(within(mine).getByRole("button", { name: "Remind Tina Vo" }));
  await waitFor(() => expect(api.remind_shift_request).toHaveBeenCalledWith(5n));
  expect(await screen.findByText("Reminded: 2")).toBeInTheDocument();
  const openList = screen.getByRole("region", { name: "Open shifts" });
  expect(within(openList).getByText(/Plano · Nail tech/)).toBeInTheDocument();
  fireEvent.click(within(openList).getByRole("button", { name: "Ask for it" }));
  await waitFor(() => expect(api.ask_for_shift).toHaveBeenCalledWith({ __kind__: "Open", Open: { open_shift_id: 4n } }));
});

test("Remind rests until the 12 hours are up", async () => {
  const api = {
    my_schedule: okv({ shifts: [], pins: [], asks: [] }),
    my_shift_requests: okv([request({ reminded_at_ns: nsAt(NOW_MS - 3_600_000), remind_from_ns: nsAt(NOW_MS + 11 * 3_600_000) })]),
    my_open_shifts: okv([]),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  const button = await screen.findByRole("button", { name: /You can remind again at/ });
  expect(button).toBeDisabled();
});

test("staff ask for any day and time at their place", async () => {
  const api = {
    my_schedule: okv({ shifts: [], pins: [], asks: [] }),
    my_shift_requests: okv([]),
    my_open_shifts: okv([]),
    ask_for_shift: okv(9n),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  const form = await screen.findByRole("region", { name: "Ask for a shift" });
  const send = within(form).getByRole("button", { name: "Send request" });
  expect(send).toBeDisabled();
  fireEvent.change(within(form).getByLabelText("Day"), { target: { value: "2026-12-26" } });
  fireEvent.change(within(form).getByLabelText("Note (optional)"), { target: { value: "I can stay late" } });
  fireEvent.click(send);
  await waitFor(() => expect(api.ask_for_shift).toHaveBeenCalledWith({ __kind__: "Slot", Slot: { place_id: 3n, day: "2026-12-26", start_min: 600, end_min: 1080, note: "I can stay late" } }));
  expect(await within(form).findByText(/Request sent/)).toBeInTheDocument();
});

test("a planner approves, sends back with a reason, and can't approve over a clash", async () => {
  const api = {
    shift_requests_to_approve: okv([request(), request({ id: 6n, person_name: "Lily Nguyen", clash: true }), request({ id: 7n, place_id: 99n })]),
    open_shifts_at: okv([{ ...open, asked: 1 }]),
    decide_shift_request: okv(null),
    post_open_shift: okv(10n),
    remove_open_shift: okv(null),
  };
  render(<ShiftRequestsPanel api={api as never} place="3" />, { wrapper });
  const panel = await screen.findByRole("region", { name: "Requests from the team" });
  // Only this place's requests.
  expect(await within(panel).findAllByRole("listitem")).toHaveLength(2);
  expect(within(panel).getAllByText("23 h that week if approved")).toHaveLength(2);
  const lily = within(panel).getAllByRole("listitem")[1];
  expect(within(lily).getByRole("alert")).toHaveTextContent("Overlaps another of their shifts");
  expect(within(lily).getByRole("button", { name: "Approve" })).toBeDisabled();
  const mai = within(panel).getAllByRole("listitem")[0];
  fireEvent.click(within(mai).getByRole("button", { name: "Send back" }));
  const confirm = within(mai).getByRole("button", { name: "Send back" });
  expect(confirm).toBeDisabled();
  fireEvent.change(within(mai).getByLabelText("Why are you sending it back?"), { target: { value: "Full that day" } });
  fireEvent.click(confirm);
  await waitFor(() => expect(api.decide_shift_request).toHaveBeenCalledWith(5n, false, "Full that day"));
  fireEvent.click(within(lily).getByRole("button", { name: "Send back" }));
  const openSection = screen.getByRole("region", { name: "Open shifts" });
  expect(within(openSection).getByText(/Asked: 1/)).toBeInTheDocument();
  fireEvent.change(within(openSection).getByLabelText("Open shift day"), { target: { value: "2026-12-30" } });
  fireEvent.click(within(openSection).getByRole("button", { name: "Post open shift" }));
  await waitFor(() => expect(api.post_open_shift).toHaveBeenCalledWith({ place_id: 3n, day: "2026-12-30", start_min: 720, end_min: 1200, note: undefined }));
});

test("approving tells the planner who got the shift", async () => {
  const api = {
    shift_requests_to_approve: okv([request()]),
    open_shifts_at: okv([]),
    decide_shift_request: okv(null),
  };
  render(<ShiftRequestsPanel api={api as never} place="3" />, { wrapper });
  fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
  await waitFor(() => expect(api.decide_shift_request).toHaveBeenCalledWith(5n, true, null));
  expect(await screen.findByText("Approved: Mai Pham has the shift and was told")).toBeInTheDocument();
});

test("a place whose rules allow only open shifts hides the any-time form (#598)", async () => {
  const api = {
    my_schedule: okv({ shifts: [], pins: [], asks: [{ place_id: 3n, open_shifts: true, any_time: false }] }),
    my_shift_requests: okv([]),
    my_open_shifts: okv([]),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  await waitFor(() => expect(api.my_schedule).toHaveBeenCalled());
  await screen.findByRole("region", { name: "Open shifts" });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Ask for a shift" })).toBeNull());
});
