import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { vi, type Mocked } from "vitest";
import type { PerfReviewSummaryView, PerfReviewView } from "../bindings/organization/organization";
import { NodeKindKey, PerfReviewOpener, PerfReviewStep, RoleKey } from "../bindings/organization/enums";
import { defaultCycle, PerfReviewsScreen, ratingText, stepKey, teamSummary, type ReviewsApi, type ReviewVault } from "./PerfReviews";

const enc = (v: unknown) => new TextEncoder().encode(JSON.stringify(v));
// Seals to "identity|json" so a test can see which identity each copy is for.
const vault: ReviewVault = {
  seal: async (_api, id, v) => enc({ to: new TextDecoder().decode(id), v }),
  key: async () => ({ vetKey: "k", version: 1 }),
  open: (_k, ct) => (JSON.parse(new TextDecoder().decode(ct)) as { v: unknown }).v,
};

const cycle = { id: 1n, name: "2026", first_day: "2026-01-01", last_day: "2026-12-31", self_due: "2027-01-10", manager_due: "2027-01-20" };
const summary = (extra: Partial<PerfReviewSummaryView> = {}): PerfReviewSummaryView => ({
  id: 7n,
  cycle_id: 1n,
  person_id: 3n,
  person_name: "Ann",
  company_id: 2n,
  place_id: 5n,
  reviewer_id: 4n,
  reviewer_name: "Mia",
  step: PerfReviewStep.Open,
  self_sent: false,
  manager_drafted: false,
  rating_x10: undefined,
  mine_to_write: false,
  ...extra,
});
const areas = [
  { id: 1n, name: "Reliability" },
  { id: 2n, name: "Teamwork" },
];
const review = (extra: Partial<PerfReviewView> = {}, s: Partial<PerfReviewSummaryView> = {}): PerfReviewView => ({
  summary: summary(s),
  cycle,
  areas,
  ratings: [],
  opens_with: PerfReviewOpener.Reviewer,
  hr_version: 2,
  sealed_hr_version: 2,
  self_text: enc({ v: { text: "I opened every day" } }),
  manager_text: undefined,
  reply_text: undefined,
  signed_at_ns: undefined,
  acknowledged_at_ns: undefined,
  ...extra,
});

function fakeApi(r: PerfReviewView, team: PerfReviewSummaryView[] = [r.summary]) {
  return {
    perf_review_cycles: vi.fn(async () => ({ __kind__: "Ok", Ok: [cycle] })),
    perf_review_team: vi.fn(async () => ({ __kind__: "Ok", Ok: team })),
    my_perf_reviews: vi.fn(async () => ({ __kind__: "Ok", Ok: [r.summary] })),
    perf_review: vi.fn(async () => ({ __kind__: "Ok", Ok: r })),
    perf_review_areas: vi.fn(async () => ({ __kind__: "Ok", Ok: areas })),
    start_perf_review_cycle: vi.fn(async () => ({ __kind__: "Ok", Ok: { cycle_id: 2n, reviews: 5 } })),
    save_perf_self_review: vi.fn(async () => ({ __kind__: "Ok", Ok: null })),
    save_perf_manager_review: vi.fn(async () => ({ __kind__: "Ok", Ok: null })),
    acknowledge_perf_review: vi.fn(async () => ({ __kind__: "Ok", Ok: null })),
    time_team_hours: vi.fn(async () => ({
      __kind__: "Ok",
      Ok: { from_ns: 0n, to_ns: 0n, own_only: false, rows: [{ person_id: 3n, minutes: 90_000n, overtime_minutes: 600n, on_time_pct: 96, no_shows: 1, time_off_days: 4 }] },
    })),
    list_nodes: vi.fn(async () => ({
      __kind__: "Ok",
      Ok: [
        { id: 4n, name: "Rainier Co", kind: NodeKindKey.LegalEntity, archived: false },
        { id: 9n, name: "Golden Crumb", kind: NodeKindKey.LegalEntity, archived: false },
        { id: 5n, name: "Seattle" },
        { id: 6n, name: "Tacoma" },
      ],
    })),
    sensitive_public_key: vi.fn(),
    sensitive_key: vi.fn(),
  } as unknown as Mocked<ReviewsApi>;
}

function show(api: ReviewsApi, roles: RoleKey[], search = "") {
  window.history.replaceState(null, "", `/people/reviews${search}`);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <PerfReviewsScreen api={api} roles={new Set(roles)} vault={vault} nowMs={new Date(2026, 11, 16, 12).getTime()} />
    </QueryClientProvider>,
  );
}

const decoded = (b: Uint8Array) => JSON.parse(new TextDecoder().decode(b)) as { to: string; v: unknown };

test("steps, ratings, the team average and a new cycle's dates", () => {
  expect(stepKey(summary())).toBe("perf.step.waiting");
  expect(stepKey(summary({ self_sent: true }))).toBe("perf.step.selfIn");
  expect(stepKey(summary({ self_sent: true, manager_drafted: true }))).toBe("perf.step.draft");
  expect(stepKey(summary({ step: PerfReviewStep.Signed }))).toBe("perf.step.signed");
  expect(ratingText(42)).toBe("4.2");
  expect(ratingText(undefined)).toBe("—");
  expect(teamSummary([summary({ step: PerfReviewStep.Signed, rating_x10: 40 }), summary({ step: PerfReviewStep.Acknowledged, rating_x10: 35 }), summary()])).toEqual({ done: 2, avgX10: 38 });
  expect(defaultCycle(new Date(2026, 11, 16).getTime())).toMatchObject({ name: "2026", first_day: "2026-01-01", last_day: "2026-12-31", self_due: "2026-12-30" });
  expect(defaultCycle(new Date(2027, 0, 5).getTime()).first_day).toBe("2026-01-01");
});

test("the team tab lists each review with its step and the cycle summary", async () => {
  const api = fakeApi(review(), [summary({ mine_to_write: true, self_sent: true }), summary({ id: 8n, person_name: "Bao", place_id: 6n, step: PerfReviewStep.Signed, rating_x10: 45 })]);
  show(api, [RoleKey.LocationManager]);
  expect(await screen.findByText("Bao")).toBeTruthy();
  expect(screen.getByTestId("perf-summary").textContent).toContain("1 of 2 signed");
  expect(screen.getByTestId("perf-summary").textContent).toContain("4.5");
  expect(screen.getByRole("button", { name: "Write" })).toBeTruthy();
  const places = await screen.findByRole("list", { name: "By place" });
  expect(within(places).getByText("Tacoma")).toBeTruthy();
  expect(places.textContent).toContain("1 of 1 signed · team average 4.5");
  // Only HR, the owner and admins start cycles.
  expect(screen.queryByRole("button", { name: "Start a review cycle" })).toBeNull();
});

test("HR starts a cycle", async () => {
  const api = fakeApi(review());
  show(api, [RoleKey.HrManager]);
  fireEvent.click(await screen.findByRole("button", { name: "Start a review cycle" }));
  // Each company runs its own cycle (#618): the first is picked, another can be.
  const company = await screen.findByRole("combobox", { name: "Company" });
  expect((company as HTMLSelectElement).value).toBe("4");
  fireEvent.change(company, { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Start cycle" }));
  await waitFor(() => expect(api.start_perf_review_cycle).toHaveBeenCalled());
  expect(api.start_perf_review_cycle.mock.calls[0][0]).toMatchObject({ first_day: "2026-01-01", last_day: "2026-12-31", company_id: 9n });
  expect(await screen.findByText("Started: 5 reviews opened.")).toBeTruthy();
});

test("the reviewer rates every area, writes notes sealed three ways and signs off", async () => {
  const api = fakeApi(review({}, { mine_to_write: true, self_sent: true }));
  show(api, [RoleKey.LocationManager], "?review=7");
  expect(await screen.findByText("I opened every day")).toBeTruthy();
  expect((await screen.findByTestId("perf-facts")).textContent).toContain("1500 hours worked");
  const sign = screen.getByRole("button", { name: "Sign off" }) as HTMLButtonElement;
  expect(sign.disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Reliability: 4 of 5" }));
  fireEvent.click(screen.getByRole("button", { name: "Teamwork: 5 of 5" }));
  fireEvent.change(screen.getByLabelText("What went well"), { target: { value: "Calm on busy days" } });
  fireEvent.change(screen.getByLabelText("Goals for next period"), { target: { value: "Train a new hire" } });
  expect(sign.disabled).toBe(false);
  fireEvent.click(sign);
  await waitFor(() => expect(api.save_perf_manager_review).toHaveBeenCalled());
  const [id, input] = api.save_perf_manager_review.mock.calls[0] as [
    bigint,
    { sign: boolean; hr_version: number; ratings: { area_id: bigint; rating: number }[]; text: { hr: Uint8Array; person: Uint8Array; reviewer: Uint8Array }; reason?: string },
  ];
  expect(id).toBe(7n);
  expect(input.sign).toBe(true);
  expect(input.reason).toBeUndefined();
  expect(input.ratings).toEqual([
    { area_id: 1n, rating: 4 },
    { area_id: 2n, rating: 5 },
  ]);
  expect(decoded(input.text.hr)).toEqual({ to: "hr:2:v2", v: { well: "Calm on busy days", goals: "Train a new hire" } });
  expect(decoded(input.text.person).to).toBe("person:3");
  expect(decoded(input.text.reviewer).to).toBe("person:4");
});

test("the person reads a signed review, replies and acknowledges", async () => {
  const r = review(
    {
      opens_with: PerfReviewOpener.Person,
      ratings: [
        { area_id: 1n, rating: 4 },
        { area_id: 2n, rating: 5 },
      ],
      manager_text: enc({ v: { well: "Calm on busy days", goals: "Train a new hire" } }),
    },
    { step: PerfReviewStep.Signed, rating_x10: 45, self_sent: true },
  );
  const api = fakeApi(r);
  show(api, [RoleKey.Staff], "?review=7");
  expect(await screen.findByText("Calm on busy days")).toBeTruthy();
  // No tabs for staff, and no rating buttons.
  expect(screen.queryByRole("tab")).toBeNull();
  expect(screen.queryByRole("button", { name: "Reliability: 4 of 5" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Your reply"), { target: { value: "Thanks" } });
  fireEvent.click(screen.getByRole("button", { name: "Acknowledge" }));
  await waitFor(() => expect(api.acknowledge_perf_review).toHaveBeenCalled());
  const [, version, reply] = api.acknowledge_perf_review.mock.calls[0] as [bigint, number, { hr: Uint8Array }];
  expect(version).toBe(2);
  expect(decoded(reply.hr).v).toEqual({ text: "Thanks" });
});

test("the person writes a self review while it is open", async () => {
  const api = fakeApi(review({ opens_with: PerfReviewOpener.Person, self_text: undefined }));
  show(api, [RoleKey.Staff], "?review=7");
  const box = await screen.findByLabelText("Self review");
  fireEvent.change(box, { target: { value: "Opened on time" } });
  fireEvent.click(screen.getByRole("button", { name: "Send self review" }));
  await waitFor(() => expect(api.save_perf_self_review).toHaveBeenCalled());
  const [, , text] = api.save_perf_self_review.mock.calls[0] as [bigint, number, { person: Uint8Array }];
  expect(decoded(text.person)).toEqual({ to: "person:3", v: { text: "Opened on time" } });
  // My reviews lists it.
  expect(within(screen.getByRole("list")).getByText(/2026/)).toBeTruthy();
});
