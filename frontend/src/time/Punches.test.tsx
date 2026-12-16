// Forgotten punches (#459, board 58): undo a mistap, fix my time, approve or
// send back a fix, the clock rules, and busy days on the Timeline.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { ClockCheckMode, ClockCheckKind, NodeKindKey, TimeFixStatus } from "../bindings/organization/enums";
import type { MyTimeView, NodeView, TimeFixView } from "../bindings/organization/organization";
import { ClockRules } from "./ClockRules";
import { FixApprovals, FixTime, nsOfLocal } from "./FixTime";
import { TimelineScreen } from "./Timeline";
import { UndoBar } from "./UndoBar";
import { pressable } from "../test-utils";

const ME = "aaaaa-aa";
function wrap(api: Record<string, unknown> = {}) {
  const value = { state: "signed-in", principal: ME, api, signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>
      <AuthValueProvider value={value}>{children}</AuthValueProvider>
    </QueryClientProvider>
  );
}
const nodes: NodeView[] = [
  { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: "UTC", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Austin", parent_id: 1n, time_zone: "UTC", archived: false },
];
const my: MyTimeView = { in_directory: true, places: [{ job_id: 5n, place_id: 3n, tag_required: false, check: ClockCheckMode.Off }], passkeys: [], recent: [] };

test("Undo shows for a minute after a tap and takes it back", async () => {
  const undo = vi.fn(async () => undefined);
  const { rerender } = render(<UndoBar tap={{ kind: "in", atMs: 1_000 }} undo={undo} nowMs={9_000} />);
  expect(screen.getByRole("status")).toHaveTextContent("Clocked in. Tapped by mistake?");
  fireEvent.click(screen.getByRole("button", { name: "Undo · 0:52" }));
  expect(undo).toHaveBeenCalled();
  rerender(<UndoBar tap={{ kind: "in", atMs: 1_000 }} undo={undo} nowMs={61_001} />);
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
});

test("staff ask to add a shift they didn't clock, with a reason", async () => {
  const request = vi.fn(async () => ({ __kind__: "Ok", Ok: 1n }));
  const api = { my_time_fixes: async () => ({ __kind__: "Ok", Ok: [] }), request_time_fix: request };
  render(<FixTime my={my} nodes={nodes} />, { wrapper: wrap(api) });
  fireEvent.change(screen.getByLabelText("Clock-in time"), { target: { value: "2026-12-15T09:00" } });
  fireEvent.change(screen.getByLabelText(/^Clock-out time/), { target: { value: "2026-12-15T17:30" } });
  fireEvent.change(screen.getByLabelText(/What happened/), { target: { value: "Phone was dead" } });
  fireEvent.click(screen.getByRole("button", { name: "Send to my manager" }));
  await screen.findByText("Sent. Your manager will look at it.");
  expect(request).toHaveBeenCalledWith({
    entry_id: undefined,
    job_id: 5n,
    start_ns: nsOfLocal("2026-12-15T09:00"),
    end_ns: nsOfLocal("2026-12-15T17:30"),
    reason: "Phone was dead",
  });
});

const fix: TimeFixView = {
  id: 9n,
  person_id: 2n,
  person_name: "Alex N.",
  place_id: 3n,
  entry_id: 4n,
  was_start_ns: nsOfLocal("2026-12-15T10:30")!,
  start_ns: nsOfLocal("2026-12-15T09:00")!,
  reason: "My phone was dead when I got in",
  status: TimeFixStatus.Pending,
  created_at_ns: 0n,
};

test("a manager approves a fix, or sends it back with a reason", async () => {
  const onDecide = vi.fn(async () => undefined);
  render(<FixApprovals fixes={[fix]} nodes={nodes} onDecide={onDecide} />);
  expect(screen.getByText("“My phone was dead when I got in”")).toBeInTheDocument();
  expect(screen.getByText(/^Was /)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  const back = screen.getByRole("button", { name: "Send back" });
  expect(back).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Why are you sending it back?"), { target: { value: "You came at 10" } });
  fireEvent.click(back);
  await waitFor(() => expect(onDecide).toHaveBeenCalledWith(9n, false, "You came at 10"));
  fireEvent.click(await pressable("Approve"));
  await waitFor(() => expect(onDecide).toHaveBeenCalledWith(9n, true));
});

test("the owner sets the clock rules for a place; empty follows the default", async () => {
  const onSave = vi.fn(async () => undefined);
  render(<ClockRules rules={[]} nodes={nodes} onSave={onSave} />);
  expect(screen.getByLabelText(/Clock out automatically after/)).toHaveAttribute("placeholder", "Default 12");
  fireEvent.change(screen.getByLabelText(/Flag a day with more than/), { target: { value: "8" } });
  fireEvent.click(screen.getByRole("button", { name: "Save rules" }));
  await screen.findByText("Saved");
  expect(onSave).toHaveBeenCalledWith({ node_id: 1n, auto_out_hours: undefined, busy_punches: 8, fix_days: undefined });
});

test("a busy day shows on the Timeline", () => {
  const bar = {
    entry_id: 1n,
    place_id: 3n,
    started_at_ns: 0n,
    ended_at_ns: 3_600_000_000_000n,
    forgotten: false,
    offline: false,
    check: ClockCheckKind.NotAsked,
    check_new_device: false,
    has_photo: false,
    auto_closed: false,
  };
  render(
    <TimelineScreen
      mode="day"
      fromMs={0}
      nowMs={86_400_000}
      nodes={nodes}
      data={{
        from_ns: 0n,
        to_ns: 86_400_000_000_000n,
        own_only: false,
        rows: [{ person_id: 1n, person_name: "Bao", bars: [bar], minutes: 60n, overtime_minutes: 0n, busy_days: [{ date: "2026-12-15", punches: 8 }] }],
      }}
    />,
  );
  expect(screen.getByText("! 8 clock-ins and outs on 2026-12-15")).toBeInTheDocument();
});
