import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render as rtlRender, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import type { TeamHoursRowView, TeamHoursView } from "../bindings/organization/organization";
import { LaborTile, onTimeRate, periodFromAddress, periodRange, rowFlags, TeamHoursScreen, TeamHoursTab } from "./TeamHours";

const signedIn = { state: "signed-in", principal: "aaaaa-aa", signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
const wrapper = ({ children }: { children: ReactNode }) => <AuthValueProvider value={signedIn}>{children}</AuthValueProvider>;
const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper });

const H = 3_600_000;
const ns = (ms: number) => BigInt(ms) * 1_000_000n;
// Wednesday 2026-12-16, 3 pm local.
const WED = new Date(2026, 11, 16, 15).getTime();
const MON = new Date(2026, 11, 14).getTime();

const row = (extra: Partial<TeamHoursRowView>): TeamHoursRowView => ({
  person_id: 1n,
  person_name: "Ann",
  place_id: 5n,
  minutes: 0n,
  scheduled_minutes: 0n,
  overtime_minutes: 0n,
  last_week_minutes: 0n,
  on_time: 0,
  late: 0,
  no_shows: 0,
  not_in_yet: 0,
  on_time_pct: undefined,
  first_in_ns: undefined,
  last_out_ns: undefined,
  clocked_in_now: false,
  missed_clock_outs: 0,
  time_off_days: 0,
  ...extra,
});
const data = (rows: TeamHoursRowView[], from = MON, to = MON + 7 * 24 * H): TeamHoursView => ({ from_ns: ns(from), to_ns: ns(to), rows, own_only: false });
const nodes = [{ id: 5n, name: "Seattle", kind: "Location", time_zone: "America/Los_Angeles", archived: false } as never];

test("today, this week and this year run from local midnight, Monday and Jan 1", () => {
  expect(periodRange(WED, "today")).toEqual([new Date(2026, 11, 16).getTime(), new Date(2026, 11, 17).getTime()]);
  expect(periodRange(WED, "week")).toEqual([MON, new Date(2026, 11, 21).getTime()]);
  expect(periodRange(WED, "year")).toEqual([new Date(2026, 0, 1).getTime(), WED]);
  expect(periodFromAddress("?tab=hours&period=year")).toBe("year");
  expect(periodFromAddress("?tab=hours&period=nope")).toBe("today");
});

test("the on-time rate counts only started shifts, and flags call out what needs a look", () => {
  expect(onTimeRate([row({ on_time: 3, late: 1 }), row({ no_shows: 1 })])).toBe(60);
  expect(onTimeRate([row({})])).toBeUndefined();
  expect(rowFlags(row({ last_week_minutes: 2310n }), "week").map((f) => f.key)).toEqual(["hours.flagNear"]);
  expect(rowFlags(row({ overtime_minutes: 90n, last_week_minutes: 2490n }), "week").map((f) => f.key)).toEqual(["hours.flagOvertime"]);
  expect(rowFlags(row({ late: 1, not_in_yet: 0 }), "today").map((f) => f.key)).toEqual(["hours.flagLate"]);
});

test("the week shows worked against scheduled, on time, overtime and a near-overtime flag", () => {
  render(
    <TeamHoursScreen
      period="week"
      nodes={nodes}
      data={data([
        row({ minutes: 1800n, scheduled_minutes: 1920n, on_time: 4, on_time_pct: 100 }),
        row({ person_id: 2n, person_name: "Duc", minutes: 2310n, scheduled_minutes: 2160n, last_week_minutes: 2310n, on_time: 4, late: 1, on_time_pct: 80 }),
      ])}
    />,
  );
  const tiles = screen.getByRole("list", { name: "Summary" });
  expect(within(tiles).getByText("68:30")).toBeInTheDocument();
  expect(within(tiles).getByText("89%")).toBeInTheDocument();
  const duc = screen.getByRole("row", { name: /Duc/ });
  expect(within(duc).getByText("+2:30")).toBeInTheDocument();
  expect(within(duc).getByText("80%")).toBeInTheDocument();
  expect(within(duc).getByText("Near overtime: 1:30 left")).toBeInTheDocument();
  expect(within(screen.getByRole("row", { name: /Ann/ })).getByText("Seattle")).toBeInTheDocument();
});

test("today shows who is in, who is late and who hasn't come in", () => {
  render(
    <TeamHoursScreen
      period="today"
      nodes={nodes}
      data={data(
        [
          row({ minutes: 330n, scheduled_minutes: 480n, clocked_in_now: true, first_in_ns: ns(WED - 6 * H), on_time: 1 }),
          row({ person_id: 2n, person_name: "Jordan", scheduled_minutes: 360n, not_in_yet: 1 }),
        ],
        new Date(2026, 11, 16).getTime(),
        new Date(2026, 11, 17).getTime(),
      )}
    />,
  );
  expect(within(screen.getByRole("row", { name: /Ann/ })).getByText("In now")).toBeInTheDocument();
  const jordan = screen.getByRole("row", { name: /Jordan/ });
  expect(within(jordan).getByText("Not in yet")).toBeInTheDocument();
  expect(within(jordan).getByText("Not in yet for their shift")).toBeInTheDocument();
  const late = screen.getByText("Late or not in").parentElement!;
  expect(within(late).getByText("1")).toBeInTheDocument();
});

test("the tab opens on today, switches to the year, and exports through the canister", async () => {
  window.history.replaceState(null, "", "/time?tab=hours");
  const csv = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: "Person\r\n" }));
  const api = {
    time_team_hours: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: data([row({ minutes: 60n })]) })),
    time_team_hours_csv: csv,
  };
  URL.createObjectURL = vi.fn(() => "blob:x");
  URL.revokeObjectURL = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TeamHoursTab api={api as never} nodes={nodes} />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("row", { name: /Ann/ })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Today" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "This year" }));
  expect(window.location.search).toContain("period=year");
  await waitFor(() => expect(api.time_team_hours).toHaveBeenCalledTimes(2));
  expect(await screen.findByText("Hours worked")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Export CSV" }));
  await waitFor(() => expect(csv).toHaveBeenCalled());
});

const share = (sales: bigint, labor: bigint | undefined, pct: number | undefined) => ({ place_id: undefined, sales_cents: sales, labor_cents: labor, people: 4, pct });

test("labor cost shows for the books' readers on this week and the year, never today", async () => {
  window.history.replaceState(null, "", "/time?tab=hours&period=week");
  const laborShare = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: { places: [], total: share(400_000n, 100_000n, 25) } }));
  const api = { time_team_hours: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: data([row({ minutes: 60n })]) })), time_team_hours_csv: vi.fn(), time_labor_share: laborShare };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TeamHoursTab api={api as never} nodes={nodes} labor />
    </QueryClientProvider>,
  );
  const tile = await screen.findByTestId("labor-tile");
  expect(tile.textContent).toContain("25%");
  expect(tile.textContent).toContain("$1,000 of $4,000 in sales");
  fireEvent.click(screen.getByRole("button", { name: "Today" }));
  await waitFor(() => expect(screen.queryByTestId("labor-tile")).toBeNull());
  expect(laborShare).toHaveBeenCalledTimes(1);
});

test("labor cost says no sales yet, hides small places, and isn't asked for without the books", async () => {
  expect(render(<LaborTile data={{ places: [], total: share(0n, 0n, undefined) }} />).container.textContent).toContain("No sales yet");
  expect(render(<LaborTile data={{ places: [], total: share(500n, undefined, undefined) }} />).container.textContent).toContain("Hidden: fewer than 3 people");
  window.history.replaceState(null, "", "/time?tab=hours&period=week");
  const laborShare = vi.fn();
  const api = { time_team_hours: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: data([row({ minutes: 60n })]) })), time_team_hours_csv: vi.fn(), time_labor_share: laborShare };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TeamHoursTab api={api as never} nodes={nodes} />
    </QueryClientProvider>,
  );
  expect(await screen.findAllByRole("row", { name: /Ann/ })).not.toHaveLength(0);
  expect(laborShare).not.toHaveBeenCalled();
});
