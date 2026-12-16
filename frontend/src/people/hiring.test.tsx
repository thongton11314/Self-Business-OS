import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { ChecklistKind, HireStatus, NodeKindKey, PayTypeKey, RoleKey, type JobTitleView, type MyOnboardingView, type NodeView } from "../bindings/organization/organization";
import { approverText, HireForm, OnboardingScreen, payCents, PersonHrScreen } from "./Hiring";
import { loadVietnamese, setLanguage } from "../i18n";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

const nodes: NodeView[] = [
  { id: 2n, kind: NodeKindKey.LegalEntity, name: "Company A", time_zone: "America/Chicago", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "North", parent_id: 2n, legal_entity_id: 2n, time_zone: "America/Chicago", archived: false },
];
const titles: JobTitleView[] = [
  {
    id: 7n,
    name: "Barista",
    pay_type: PayTypeKey.Hourly,
    pay_min_cents: 1_600n,
    pay_max_cents: 2_200n,
    billable: false,
    default_role: RoleKey.Staff,
    archived: false,
  },
];

test("pay is read as dollars and approvals are said in words", () => {
  expect(payCents("18.50")).toBe(1_850n);
  expect(payCents("$52,000")).toBe(5_200_000n);
  expect(payCents("abc")).toBeUndefined();
  expect(payCents("0")).toBeUndefined();
  expect(approverText({ needs_owner: false, status: HireStatus.Submitted })).toBe("Waiting for HR");
  expect(approverText({ needs_owner: true, status: HireStatus.Submitted })).toMatch(/owner/);
  expect(approverText({ needs_owner: true, status: HireStatus.Approved })).toBe("Approved");
});

test("a manager requests a hire at their location", async () => {
  const onSave = vi.fn(async () => {});
  render(<HireForm company={2n} nodes={nodes} titles={titles} onSave={onSave} cancel={() => {}} />);
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Riley New" } });
  fireEvent.change(screen.getByLabelText("Job title"), { target: { value: "7" } });
  expect(screen.getByText(/Within Barista's range \(\$16.00 to \$22.00\) HR approves/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Start date"), { target: { value: "2026-12-20" } });
  fireEvent.change(screen.getByLabelText(/^Pay \(per hour/), { target: { value: "18.50" } });
  fireEvent.click(screen.getByRole("button", { name: "Send for approval" }));
  await waitFor(() => expect(onSave).toHaveBeenCalled());
  expect(onSave).toHaveBeenCalledWith(
    expect.objectContaining({ company_id: 2n, location_id: 3n, job_title_id: 7n, role: RoleKey.Staff, pay_cents: 1_850n, start_date: "2026-12-20", email: undefined }),
  );
});

test("recording a last day ends access and shows the offboarding checklist", async () => {
  let recorded = false;
  const api = {
    hr_checklists: vi.fn(async () => ({
      __kind__: "Ok" as const,
      Ok: recorded
        ? {
            tasks: [{ id: 9n, kind: ChecklistKind.Offboarding, item: "Equipment returned", by_new_hire: false, done: false, needs_review: false, submitted: false }],
            last_day: { last_day: "2026-12-31", reason: "Moving away", access_ends_ns: 1_798_783_200_000_000_000n },
          }
        : { tasks: [] },
    })),
    record_last_day: vi.fn(async () => {
      recorded = true;
      return { __kind__: "Ok" as const, Ok: 1n };
    }),
    set_hr_task: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
  };
  wrap(<PersonHrScreen api={api as never} principal="p" person={{ id: 5n, display_name: "Riley" }} />);
  fireEvent.change(await screen.findByLabelText("Last day"), { target: { value: "2026-12-31" } });
  fireEvent.change(screen.getByLabelText("Reason"), { target: { value: "Moving away" } });
  fireEvent.click(screen.getByRole("button", { name: "Record last day" }));
  expect(await screen.findByText("Last day 2026-12-31")).toBeInTheDocument();
  expect(api.record_last_day).toHaveBeenCalledWith({ person_id: 5n, last_day: "2026-12-31", reason: "Moving away" });
  fireEvent.click(screen.getByLabelText(/Equipment returned/));
  await waitFor(() => expect(api.set_hr_task).toHaveBeenCalledWith(9n, true));
});

test("a new hire sees only onboarding, and ticks their own items", () => {
  const data: MyOnboardingView = {
    person_id: 5n,
    display_name: "Riley",
    place: "North",
    start_date: "2026-12-20",
    starts_at_ns: 1_797_660_000_000_000_000n,
    tasks: [
      { id: 1n, kind: ChecklistKind.Onboarding, item: "Personal and tax details", by_new_hire: true, done: false, needs_review: false, submitted: false },
      { id: 2n, kind: ChecklistKind.Onboarding, item: "Uniform", by_new_hire: false, done: false, needs_review: false, submitted: false },
    ],
  };
  const onTick = vi.fn();
  render(<OnboardingScreen data={data} onTick={onTick} />);
  expect(screen.getByText(/You start at North on 2026-12-20/)).toBeInTheDocument();
  fireEvent.click(screen.getByLabelText(/Personal and tax details/));
  expect(onTick).toHaveBeenCalledWith(expect.objectContaining({ id: 1n }), true);
  expect((screen.getByLabelText(/Uniform/) as HTMLInputElement).disabled).toBe(true);
});

test("in Vietnamese, the hire form reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    render(<HireForm company={2n} nodes={nodes} titles={titles} onSave={async () => {}} cancel={() => {}} />);
    expect(screen.getByRole("button", { name: "Gửi để duyệt" })).toBeInTheDocument();
    expect(screen.getByText("Khi chức danh không có khung lương, chủ sở hữu duyệt.", { exact: false })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
