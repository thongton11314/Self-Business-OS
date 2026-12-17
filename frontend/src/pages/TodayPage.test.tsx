import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render as rtlRender, screen, waitFor } from "@testing-library/react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import type { ReactNode } from "react";
import {
  TaskKindKey,
  TimeOffRequestKind,
  TimeOffRequestStatus,
  type MyTimeView,
  type PayStubView,
  type TaskView,
  type TimeEntryView,
  type TimeOffRequestView,
} from "../bindings/organization/organization";
import { ClockCard, estimateCents, ForYouCard, minutesByDay, nextPayday, PaydayCard, TimeOffCard, WeekCard } from "./TodayPage";
import { nsOf } from "./TimePage";

const signedIn = { state: "signed-in", principal: "aaaaa-aa", signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
const wrapper = ({ children }: { children: ReactNode }) => <AuthValueProvider value={signedIn}>{children}</AuthValueProvider>;
const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper });

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const at = (s: string) => new Date(s).getTime();

const stub = (over: Partial<PayStubView> = {}): PayStubView => ({
  import_id: 1n,
  company_id: 7n,
  company_name: "Pho Place",
  period_start: "2026-11-23",
  period_end: "2026-12-06",
  pay_date: "2026-12-11",
  gross_cents: 0n,
  net_cents: 0n,
  deposit_cents: 0n,
  cash_pay_cents: 0n,
  deductions_cents: 0n,
  employee_taxes_cents: 0n,
  reimbursement_cents: 0n,
  paycheck_tips_cents: 0n,
  cash_tips_cents: 0n,
  corrected: false,
  ...over,
});

const entry = (start: string, end?: string, over: Partial<TimeEntryView> = {}): TimeEntryView =>
  ({
    id: 1n,
    job_id: 1n,
    person_id: 2n,
    person_name: "Ann",
    place_id: 3n,
    started_at_ns: nsOf(at(start)),
    ended_at_ns: end ? nsOf(at(end)) : undefined,
    forgotten: false,
    offline: false,
    cash_tips_cents: 0n,
    ...over,
  }) as TimeEntryView;

test("the next payday repeats the last stub's period and payday gap", () => {
  // Two-week periods, paid the Friday after.
  expect(nextPayday([stub()], "2026-12-14")).toMatchObject({ payDate: "2026-12-25", periodStart: "2026-12-07", periodEnd: "2026-12-20", days: 14, companyId: 7n });
  // The stub's own payday is still ahead.
  expect(nextPayday([stub()], "2026-12-10")?.payDate).toBe("2026-12-11");
  // A stale stub still lands on a payday from today on.
  expect(nextPayday([stub()], "2027-02-01")?.payDate).toBe("2027-02-05");
  // The latest stub counts, whatever the order.
  expect(nextPayday([stub(), stub({ period_start: "2026-10-26", period_end: "2026-11-08", pay_date: "2026-11-13" })], "2026-12-14")?.payDate).toBe("2026-12-25");
  expect(nextPayday([], "2026-12-14")).toBeUndefined();
});

test("the estimate is hours times the rate, or the salary's share of the period", () => {
  expect(estimateCents({ pay_cents: 1800, pay_per: "hour" }, 90, 14)).toBe(2700);
  expect(estimateCents({ pay_cents: 52_000_00, pay_per: "year" }, 0, 14)).toBe(Math.round((52_000_00 * 14) / 365));
  expect(estimateCents({}, 600, 14)).toBeUndefined();
});

test("hours fall on their day, Monday first, and an open entry runs to now", () => {
  const days = minutesByDay([entry("2026-12-14T09:00", "2026-12-14T17:00"), entry("2026-12-16T09:00")], at("2026-12-16T10:30"));
  expect(days).toEqual([480, 0, 90, 0, 0, 0, 0]);
});

const my = (over: Partial<MyTimeView> = {}): MyTimeView => ({
  in_directory: true,
  places: [{ job_id: 5n, place_id: 3n, tag_required: false, check: "Off" as never }],
  passkeys: [],
  recent: [],
  open: undefined,
  ...over,
});
const nodes = [{ id: 3n, name: "Austin", time_zone: "America/Chicago" }] as never;
const actions = () => ({ clockIn: vi.fn(async () => undefined), tag: vi.fn(async () => undefined), clockOut: vi.fn(async () => undefined) });

test("one tap clocks in, and one tap clocks out", async () => {
  const a = actions();
  const { rerender } = render(<ClockCard my={my()} nodes={nodes} actions={a} nowMs={at("2026-12-14T12:00")} />);
  expect(screen.getByText("You're not clocked in.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  await waitFor(() => expect(a.clockIn).toHaveBeenCalledWith(5n));
  rerender(<ClockCard my={my({ open: entry("2026-12-14T09:00") })} nodes={nodes} actions={a} nowMs={at("2026-12-14T12:18")} />);
  expect(screen.getByText("On the clock")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clock out" }));
  await waitFor(() => expect(a.clockOut).toHaveBeenCalledWith({ tag: {}, cash_tips_cents: 0n, note: undefined }));
  expect(screen.getByRole("link", { name: "Add cash tips or a note on Time" })).toHaveAttribute("href", "/time");
});

test("a place that needs a tag sends clock-out to Time, where it is asked for", () => {
  render(
    <ClockCard
      my={my({ places: [{ job_id: 5n, place_id: 3n, tag_required: true, check: "Off" as never }], open: entry("2026-12-14T09:00", undefined, { job_id: 5n }) })}
      nodes={nodes}
      actions={actions()}
      nowMs={at("2026-12-14T12:00")}
    />,
  );
  expect(screen.queryByRole("button", { name: "Clock out" })).not.toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Clock out" })).toHaveAttribute("href", "/time");
});

test("someone not on the team yet is told why they can't clock in", () => {
  render(<ClockCard my={my({ in_directory: false })} nodes={nodes} actions={actions()} nowMs={0} />);
  expect(screen.getByText(/once HR adds you to the team/)).toBeInTheDocument();
});

test("an owner or Global Admin with no job is offered to add their own on Team (#731)", () => {
  render(<ClockCard my={my({ places: [] })} nodes={nodes} actions={actions()} nowMs={0} addJob="/admin/people?person=7" />);
  expect(screen.getByText("No job on file yet")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Add my job" })).toHaveAttribute("href", expect.stringContaining("/admin/people?person=7"));
  expect(screen.queryByText(/Ask HR/)).toBeNull();
});

test("the week chart reads out each day's hours", () => {
  render(<WeekCard week={{ week_start: "2026-12-14", entries: [entry("2026-12-14T09:00", "2026-12-14T17:00")], sheets: [], minutes: 480n, overtime_minutes: 0n }} nowMs={at("2026-12-14T18:00")} />);
  expect(screen.getByText("8h 00m of 40 h")).toBeInTheDocument();
  expect(screen.getByRole("img").getAttribute("aria-label")).toMatch(/^Hours this week: Mon 8h 00m, Tue 0h 00m/);
});

test("the pay estimate stays hidden, and opens the sealed rate only when asked", async () => {
  const api = {
    person_sensitive: vi.fn(async () => ({ __kind__: "Ok", Ok: [{ company_id: 7n, self_ciphertext: new Uint8Array([1]) }] })),
    my_time: vi.fn(async () => ({ __kind__: "Ok", Ok: { in_directory: true, places: [], recent: [entry("2026-12-07T09:00", "2026-12-07T19:00")] } })),
    sensitive_key: vi.fn(),
    sensitive_public_key: vi.fn(),
  };
  const vault = { seal: vi.fn(), key: vi.fn(async () => ({ vetKey: {}, version: 1 })), open: vi.fn(() => ({ pay_cents: 2000, pay_per: "hour" as const })) };
  wrap(<PaydayCard api={api as never} vault={vault} personId={2n} stubs={[stub()]} nowMs={at("2026-12-14T12:00")} />);
  expect(screen.getByText(/December 25|Dec 25/)).toBeInTheDocument();
  expect(api.person_sensitive).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Show my estimate" }));
  expect(await screen.findByText("About $200.00")).toBeInTheDocument();
  expect(vault.key).toHaveBeenCalledWith(api, "me");
  fireEvent.click(screen.getByRole("button", { name: "Hide" }));
  expect(screen.queryByText("About $200.00")).not.toBeInTheDocument();
});

test("before the first pay stub, payday says when it will show", () => {
  wrap(<PaydayCard api={{} as never} vault={{} as never} personId={2n} stubs={[]} nowMs={0} />);
  expect(screen.getByText("Your next payday shows here after your first pay stub.")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "See my pay stubs" })).toHaveAttribute("href", "/me");
});

const off = (over: Partial<TimeOffRequestView>): TimeOffRequestView => ({
  id: 1n,
  person_id: 2n,
  person_name: "Ann",
  place_id: 3n,
  first_day: "2026-12-22",
  last_day: "2026-12-24",
  kind: TimeOffRequestKind.Vacation,
  minutes_per_day: 480,
  weekdays: 3,
  note: "",
  status: TimeOffRequestStatus.Approved,
  requested_at_ns: 0n,
  ...over,
});

test("time off lists what is coming and links to asking", () => {
  render(
    <TimeOffCard
      today="2026-12-14"
      requests={[
        off({}),
        off({ id: 2n, first_day: "2026-12-01", last_day: "2026-12-02" }),
        off({ id: 3n, status: TimeOffRequestStatus.SentBack }),
        off({ id: 4n, kind: TimeOffRequestKind.Sick, status: TimeOffRequestStatus.Waiting, first_day: "2026-12-30", last_day: "2026-12-30" }),
      ]}
    />,
  );
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
  expect(screen.getByText("Approved")).toBeInTheDocument();
  expect(screen.getByText("Waiting")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Ask for time off" })).toHaveAttribute("href", "/time?tab=time-off");
});

test("For you shows the first three tasks, each linking to where it is done", () => {
  const task = (id: bigint, path?: string): TaskView => ({ id, key: `k${id}`, title: `Task ${id}`, kind: TaskKindKey.Reminder, late: id === 1n, path, since_ns: 0n });
  render(<ForYouCard tasks={[task(1n, "/expenses"), task(2n), task(3n), task(4n)]} />);
  expect(screen.getAllByRole("listitem")).toHaveLength(3);
  expect(screen.getByRole("link", { name: /Task 1/ })).toHaveAttribute("href", "/expenses");
  expect(screen.getByRole("link", { name: /Task 2/ })).toHaveAttribute("href", "/home/needs-you");
  expect(screen.getByText("Late")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "See all tasks" })).toHaveAttribute("href", "/home/needs-you");
});

test("a shift clocked out automatically asks the person to fix the time they left", () => {
  const auto = entry("2026-12-07T08:00", "2026-12-07T20:00", { auto_closed: true });
  render(<ClockCard my={my({ recent: [auto] })} nodes={nodes} actions={actions()} nowMs={at("2026-12-08T09:00")} />);
  expect(screen.getByRole("status")).toHaveTextContent(/clocked out automatically after 12 hours/);
  expect(screen.getByRole("link", { name: "Fix the time I left" })).toHaveAttribute("href", "/time");
});

test("owners and Global Admins get My work even with no job (#731)", async () => {
  const { isTop } = await import("../home/WorkSwitch");
  const { RoleKey } = await import("../bindings/organization/enums");
  expect(isTop([RoleKey.Owner])).toBe(true);
  expect(isTop([RoleKey.Admin])).toBe(true);
  expect(isTop([RoleKey.LocationManager])).toBe(false);
  expect(isTop([RoleKey.Staff])).toBe(false);
});
