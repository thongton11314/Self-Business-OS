import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render as rtlRender, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import type { TimelineBarView, TimelineView } from "../bindings/organization/organization";
import { flags, hm, minutesByDay, rangeOf, TimelineScreen, TimelineTab } from "./Timeline";

const signedIn = { state: "signed-in", principal: "aaaaa-aa", signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
const wrapper = ({ children }: { children: ReactNode }) => <AuthValueProvider value={signedIn}>{children}</AuthValueProvider>;
const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper });

const H = 3_600_000;
const ns = (ms: number) => BigInt(ms) * 1_000_000n;
// Monday 2026-12-07, local midnight.
const MON = new Date(2026, 11, 7).getTime();

const bar = (from: number, to: number | undefined, extra: Partial<TimelineBarView> = {}): TimelineBarView => ({
  entry_id: BigInt(from),
  place_id: 5n,
  started_at_ns: ns(from),
  ended_at_ns: to === undefined ? undefined : ns(to),
  check: "NotAsked" as never,
  check_new_device: false,
  has_photo: false,
  auto_closed: false,
  forgotten: false,
  offline: false,
  ...extra,
});

test("a day or a week runs from local midnight", () => {
  const wed = MON + 2 * 24 * H + 15 * H;
  expect(rangeOf(wed, "day", 0)).toEqual([MON + 2 * 24 * H, MON + 3 * 24 * H]);
  expect(rangeOf(wed, "week", 0)).toEqual([MON, MON + 7 * 24 * H]);
  expect(rangeOf(wed, "week", 1)[0]).toBe(MON - 7 * 24 * H);
});

test("a shift across midnight counts on both days; an open one counts to now", () => {
  const bars = [bar(MON + 20 * H, MON + 26 * H), bar(MON + 2 * 24 * H + 9 * H, undefined)];
  expect(minutesByDay(bars, MON, 3, MON + 2 * 24 * H + 11 * H)).toEqual([240, 120, 120]);
  expect(hm(125)).toBe("2:05");
});

test("bars are flagged for missed clock-outs, edits and open shifts", () => {
  expect(flags(bar(0, undefined, { forgotten: true })).tone).toBe("missed");
  expect(flags(bar(0, 1, { edited_by: "Minh" })).tone).toBe("edited");
  expect(flags(bar(0, undefined)).tone).toBe("open");
  expect(flags(bar(0, 1)).tone).toBe("plain");
});

const data = (rows: TimelineView["rows"]): TimelineView => ({ from_ns: ns(MON), to_ns: ns(MON + 7 * 24 * H), rows, own_only: false });

test("the week shows hours per day, the week total and overtime", () => {
  const days = [0, 1, 2, 3, 4].map((d) => bar(MON + d * 24 * H + 8 * H, MON + d * 24 * H + 17 * H));
  render(
    <TimelineScreen
      mode="week"
      fromMs={MON}
      nowMs={MON + 6 * 24 * H}
      nodes={[]}
      data={data([{ person_id: 1n, person_name: "Ann", bars: days, minutes: 2700n, overtime_minutes: 300n, busy_days: [] }])}
    />,
  );
  const row = screen.getByRole("row", { name: /Ann/ });
  expect(within(row).getAllByText("9:00")).toHaveLength(5);
  expect(within(row).getByText("45:00")).toBeInTheDocument();
  expect(within(row).getByText("5:00 overtime")).toBeInTheDocument();
});

test("the day shows bars, with a missed clock-out edited by a manager named", () => {
  render(
    <TimelineScreen
      mode="day"
      fromMs={MON}
      nowMs={MON + 20 * H}
      nodes={[{ id: 5n, name: "North", kind: "Location", time_zone: "America/Chicago", archived: false } as never]}
      data={{
        ...data([{ person_id: 2n, person_name: "Bao", bars: [bar(MON + 8 * H, MON + 12 * H, { edited_by: "Minh" })], minutes: 240n, overtime_minutes: 0n, busy_days: [] }]),
        to_ns: ns(MON + 24 * H),
      }}
    />,
  );
  const b = screen.getAllByLabelText(/North .* edited by Minh/)[0];
  expect(b).toHaveAttribute("data-tone", "edited");
  expect(parseFloat(b.style.left)).toBeCloseTo((8 / 24) * 100, 2);
  expect(screen.getByText("4:00")).toBeInTheDocument();
});

test("staff see their own row only, without place filters; export goes through the canister", async () => {
  const csv = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: "Person\r\n" }));
  const api = {
    time_timeline: vi.fn(async () => ({
      __kind__: "Ok" as const,
      Ok: { ...data([{ person_id: 1n, person_name: "Ann", bars: [bar(MON + H, MON + 2 * H)], minutes: 60n, overtime_minutes: 0n, busy_days: [] }]), own_only: true },
    })),
    time_timeline_csv: csv,
  };
  URL.createObjectURL = vi.fn(() => "blob:x");
  URL.revokeObjectURL = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TimelineTab api={api as never} nodes={[]} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("You see your own time. Managers see their team's.")).toBeInTheDocument();
  expect(screen.queryByLabelText("Place")).not.toBeInTheDocument();
  expect(api.time_timeline).toHaveBeenCalledWith(null, expect.any(BigInt), expect.any(BigInt));
  fireEvent.click(screen.getByRole("button", { name: "Export CSV" }));
  await waitFor(() => expect(csv).toHaveBeenCalled());
});

test("a shift clocked out automatically is flagged like a missed one", () => {
  const b = bar(MON + 8 * H, MON + 20 * H, { auto_closed: true });
  expect(flags(b)).toEqual({ tone: "missed", notes: ["auto"] });
});
