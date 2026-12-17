// Shift swaps and give-aways (#596, boards 97 and 100).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { ClockCheckMode, NodeKindKey, ShiftSwapKind, ShiftSwapOutcome, ShiftSwapStatus } from "../bindings/organization/enums";
import type { NodeView, ShiftSwapView, ShiftView } from "../bindings/organization/organization";
import { MyShiftsTab } from "./ShiftRequests";
import { SwapApprovals } from "./ShiftSwaps";

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const nodes: NodeView[] = [
  { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: "UTC", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Plano", parent_id: 1n, time_zone: "America/Chicago", archived: false },
];
const places = [{ job_id: 9n, place_id: 3n, tag_required: false, check: ClockCheckMode.Off }];
const NOW_MS = Date.UTC(2026, 11, 16, 15);
const nsAt = (ms: number) => BigInt(ms) * 1_000_000n;
const okv = <T,>(v: T) => vi.fn(async () => ({ __kind__: "Ok", Ok: v }));

const wed: ShiftView = {
  id: 21n,
  place_id: 3n,
  person_id: 7n,
  person_name: "Hannah",
  day: "2026-12-23",
  start_min: 540,
  end_min: 1020,
  start_ns: nsAt(NOW_MS + 7 * 86_400_000),
  end_ns: nsAt(NOW_MS + 7 * 86_400_000 + 8 * 3_600_000),
  published: true,
  break_min: 0,
  confirmed_at_ns: 1n,
};
const slot = { shift_id: 21n, day: "2026-12-23", start_min: 540, end_min: 1020, start_ns: 1n, end_ns: 2n };
const swap = (over: Partial<ShiftSwapView> = {}): ShiftSwapView => ({
  id: 5n,
  kind: ShiftSwapKind.GiveAway,
  place_id: 3n,
  place_name: "Plano",
  from_person: 7n,
  from_name: "Hannah",
  from: slot,
  to_person: 8n,
  to_name: "Lily",
  status: ShiftSwapStatus.Pending,
  created_at_ns: 1n,
  waiting_on: ["Tina Vo"],
  sides: [],
  ...over,
});
const base = {
  my_shift_requests: okv([]),
  my_open_shifts: okv([]),
  my_availability: okv({ upcoming: [] }),
};

test("the ⋯ menu gives a shift to a coworker", async () => {
  const api = {
    ...base,
    my_schedule: okv({ shifts: [wed], pins: [], asks: [] }),
    my_shift_swaps: okv({ asked: [], to_answer: [] }),
    shift_swap_options: okv([{ person_id: 8n, name: "Lily", shifts: [] }]),
    ask_shift_swap: okv(5n),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  fireEvent.click(await screen.findByRole("button", { name: /More for/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Give away" }));
  const dialog = screen.getByRole("dialog");
  const ask = within(dialog).getByRole("button", { name: "Ask" });
  expect(ask).toBeDisabled();
  await within(dialog).findByRole("option", { name: "Lily" });
  fireEvent.change(within(dialog).getByLabelText("Coworker"), { target: { value: "8" } });
  fireEvent.click(ask);
  await waitFor(() => expect(api.ask_shift_swap).toHaveBeenCalledWith({ shift_id: 21n, offer: { __kind__: "GiveTo", GiveTo: { person_id: 8n } }, note: undefined }));
});

test("Can't make it offers the shift to everyone", async () => {
  const api = {
    ...base,
    my_schedule: okv({ shifts: [wed], pins: [], asks: [] }),
    my_shift_swaps: okv({ asked: [], to_answer: [] }),
    ask_shift_swap: okv(6n),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  fireEvent.click(await screen.findByRole("button", { name: /More for/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Can't make it" }));
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Offer to everyone" }));
  await waitFor(() => expect(api.ask_shift_swap).toHaveBeenCalledWith({ shift_id: 21n, offer: { __kind__: "Anyone", Anyone: null }, note: undefined }));
});

test("the coworker accepts and the person sees who it waits on", async () => {
  const api = {
    ...base,
    my_schedule: okv({ shifts: [wed], pins: [], asks: [] }),
    my_shift_swaps: okv({ asked: [swap({ id: 6n })], to_answer: [swap({ id: 7n, status: ShiftSwapStatus.Asking, from_name: "Mai" })] }),
    answer_shift_swap: okv(ShiftSwapOutcome.Done),
  };
  render(<MyShiftsTab api={api as never} places={places} nodes={nodes} nowMs={NOW_MS} />, { wrapper });
  const region = await screen.findByRole("region", { name: "Swaps and give-aways" });
  expect(await within(region).findByText("Lily said yes; waiting on Tina Vo")).toBeInTheDocument();
  // A shift with a swap waiting shows no ⋯ menu.
  expect(screen.queryByRole("button", { name: /More for/ })).not.toBeInTheDocument();
  expect(within(region).getByText(/Mai asks you to take/)).toBeInTheDocument();
  fireEvent.click(within(region).getByRole("button", { name: "Accept" }));
  await waitFor(() => expect(api.answer_shift_swap).toHaveBeenCalledWith(7n, true));
  expect(await screen.findByText("You said yes to Mai; it now waits on a manager")).toBeInTheDocument();
});

test("the approver sees overtime in hours and approves anyway", async () => {
  const api = {
    shift_swaps_to_approve: okv([swap({ sides: [{ person_id: 8n, name: "Lily", week_min: 2880, overtime_min: 480 }] })]),
    decide_shift_swap: okv(ShiftSwapOutcome.Done),
  };
  render(<SwapApprovals api={api as never} place="3" />, { wrapper });
  expect(await screen.findByText("Lily: 48 h that week after this, 8 h over 40")).toBeInTheDocument();
  expect(screen.getByText("Lily said yes")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve anyway" }));
  await waitFor(() => expect(api.decide_shift_swap).toHaveBeenCalledWith(5n, { __kind__: "Approve", Approve: null }));
  expect(await screen.findByText("Approved; both people were told")).toBeInTheDocument();
});

test("the approver offers it to someone else, and an out-of-date swap says so", async () => {
  const api = {
    shift_swaps_to_approve: okv([swap({ sides: [{ person_id: 8n, name: "Lily", week_min: 480, overtime_min: 0 }] })]),
    decide_shift_swap: okv(ShiftSwapOutcome.OutOfDate),
  };
  render(<SwapApprovals api={api as never} place="3" />, { wrapper });
  expect(await screen.findByRole("button", { name: "Approve" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Offer to someone else" }));
  await waitFor(() => expect(api.decide_shift_swap).toHaveBeenCalledWith(5n, { __kind__: "OfferToOthers", OfferToOthers: null }));
  expect(await screen.findByText("A shift changed, so this swap is out of date")).toBeInTheDocument();
});
