import { fireEvent, render as rtlRender, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { NodeKindKey, type MyTimeView, type NodeView, type TimeEntryView } from "../bindings/organization/organization";
import { MyClockScreen, TeamNowScreen, hoursText, nsOf, type ClockActions } from "./TimePage";
import { loadVietnamese, setLanguage } from "../i18n";

const signedIn = { state: "signed-in", principal: "aaaaa-aa", signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
const wrapper = ({ children }: { children: ReactNode }) => <AuthValueProvider value={signedIn}>{children}</AuthValueProvider>;
const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper });

const NOW = Date.UTC(2026, 11, 11, 18, 0);
const nodes: NodeView[] = [
  { id: 3n, kind: NodeKindKey.Location, name: "North", parent_id: 2n, time_zone: "America/Chicago", archived: false },
  { id: 4n, kind: NodeKindKey.Location, name: "South", parent_id: 2n, time_zone: "America/Chicago", archived: false },
];
const entry = (e: Partial<TimeEntryView> = {}): TimeEntryView => ({
  id: 1n,
  person_id: 1n,
  person_name: "Ann",
  job_id: 10n,
  place_id: 3n,
  started_at_ns: nsOf(NOW - 2 * 3600_000),
  cash_tips_cents: 0n,
  offline: false,
  forgotten: false,
  check: "NotAsked" as never,
  check_new_device: false,
  has_photo: false,
  auto_closed: false,
  ...e,
});
const actions = (): ClockActions => ({ clockIn: vi.fn(async () => {}), tag: vi.fn(async () => {}), clockOut: vi.fn(async () => {}) });

test("formats hours", () => {
  expect(hoursText(nsOf(NOW - 5400_000), undefined, NOW)).toBe("1.5 h");
  expect(hoursText(nsOf(NOW - 3600_000), nsOf(NOW), NOW)).toBe("1.0 h");
});

test("staff pick where to clock in", async () => {
  const my: MyTimeView = {
    in_directory: true,
    passkeys: [],
    places: [
      { job_id: 10n, place_id: 3n, tag_required: false, check: "Off" as never },
      { job_id: 11n, place_id: 4n, tag_required: true, check: "Off" as never },
    ],
    recent: [],
  };
  const a = actions();
  render(<MyClockScreen my={my} nodes={nodes} actions={a} nowMs={NOW} />);
  fireEvent.click(screen.getByRole("button", { name: "Clock in at South" }));
  await waitFor(() => expect(a.clockIn).toHaveBeenCalledWith(11n));
});

test("clocked in: tag, then clock out with cash tips", async () => {
  const my: MyTimeView = { in_directory: true, places: [{ job_id: 10n, place_id: 3n, tag_required: true, check: "Off" as never }], open: entry(), passkeys: [], recent: [entry()] };
  const a = actions();
  render(<MyClockScreen my={my} nodes={nodes} actions={a} nowMs={NOW} />);
  expect(screen.getByText(/needs a client or project/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Client or project"), { target: { value: "Wedding" } });
  fireEvent.click(screen.getByRole("button", { name: "Tag" }));
  await waitFor(() => expect(a.tag).toHaveBeenCalledWith({ project: "Wedding" }));
  fireEvent.change(screen.getByLabelText("Cash tips"), { target: { value: "lots" } });
  fireEvent.click(screen.getByRole("button", { name: "Clock out" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("dollar amount");
  fireEvent.change(screen.getByLabelText("Cash tips"), { target: { value: "25.50" } });
  fireEvent.click(screen.getByRole("button", { name: "Clock out" }));
  await waitFor(() => expect(a.clockOut).toHaveBeenCalledWith({ tag: { project: "Wedding" }, cash_tips_cents: 2550n, note: undefined }));
});

test("people not in the directory are told why they can't clock in", () => {
  render(<MyClockScreen my={{ in_directory: false, places: [], passkeys: [], recent: [] }} nodes={nodes} actions={actions()} nowMs={NOW} />);
  expect(screen.getByText(/once HR adds you/)).toBeInTheDocument();
});

test("managers see forgotten clock-outs and fix them with a reason", async () => {
  const onFix = vi.fn(async () => {});
  render(<TeamNowScreen entries={[entry({ forgotten: true, started_at_ns: nsOf(NOW - 17 * 3600_000) })]} nodes={nodes} nowMs={NOW} onFix={onFix} />);
  expect(screen.getByRole("status")).toHaveTextContent("more than 16 hours");
  fireEvent.click(screen.getByRole("button", { name: "Fix" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(onFix).toHaveBeenCalled());
  const [id, , end, reason] = (onFix as ReturnType<typeof vi.fn>).mock.calls[0];
  expect(id).toBe(1n);
  expect(typeof end).toBe("bigint");
  expect(reason).toBe("Forgot to clock out");
});

test("in Vietnamese, the clock screen reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    render(<MyClockScreen my={{ in_directory: false, places: [], passkeys: [], recent: [] }} nodes={nodes} actions={actions()} nowMs={NOW} />);
    expect(screen.getByText(/Bạn có thể chấm công sau khi b/)).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
