import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { JoinLeaveStatus, StepState, WaitsOn, type JoinLeaveStep, type JoinLeaveView } from "../bindings/organization/organization";
import { filterRows, JoiningLeavingScreen, phases, rowKey, rowOfItem, tiles, type JoinApi } from "./JoiningLeaving";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

// 2026-12-16, noon local.
const NOW = new Date(2026, 11, 16, 12).getTime();

const step = (key: string, state: StepState, waits_on: WaitsOn, more: Partial<JoinLeaveStep> = {}): JoinLeaveStep => ({
  key,
  state,
  waits_on,
  count: 0,
  needs_review: false,
  submitted: false,
  ...more,
});

const mai: JoinLeaveView = {
  leaving: false,
  hire_id: 4n,
  person_id: 40n,
  name: "Mai Pham",
  place_id: 3n,
  place: "Plano",
  job_title: "Nail technician",
  date: "2026-12-21",
  status: JoinLeaveStatus.Waiting,
  next: 4,
  steps: [
    step("hire_requested", StepState.Done, WaitsOn.Manager, { who: "Tina Vo", at_ns: 1_797_000_000_000_000_000n }),
    step("hire_approved", StepState.Done, WaitsOn.Hr, { who: "Linh Tran" }),
    step("invite_sent", StepState.Done, WaitsOn.App, { count: 1 }),
    step("invite_opened", StepState.Done, WaitsOn.Person, { who: "Mai Pham" }),
    step("email_confirmed", StepState.Waiting, WaitsOn.Person, { who: "Mai Pham" }),
    step("checklist", StepState.Waiting, WaitsOn.Manager, { who: "Tina Vo", task_id: 77n, item: "Equipment ready" }),
    step("access_starts", StepState.Scheduled, WaitsOn.App, { at_ns: 1_798_000_000_000_000_000n }),
  ],
};
const kevin: JoinLeaveView = {
  ...mai,
  hire_id: 5n,
  person_id: 50n,
  name: "Kevin Do",
  place_id: 6n,
  place: "Frisco",
  date: "2026-12-28",
  status: JoinLeaveStatus.Stuck,
  next: 3,
  steps: [
    step("hire_requested", StepState.Done, WaitsOn.Manager),
    step("hire_approved", StepState.Done, WaitsOn.Hr),
    step("invite_sent", StepState.Done, WaitsOn.App),
    step("invite_opened", StepState.Late, WaitsOn.Person, { who: "Kevin Do" }),
  ],
};
const anh: JoinLeaveView = {
  leaving: true,
  person_id: 60n,
  name: "Anh Le",
  place_id: 3n,
  place: "Plano",
  date: "2026-12-18",
  status: JoinLeaveStatus.OnTrack,
  steps: [step("last_day", StepState.Done, WaitsOn.Manager), step("access_ends", StepState.Scheduled, WaitsOn.App), step("roles_left", StepState.Done, WaitsOn.App)],
};
const hannah: JoinLeaveView = {
  ...mai,
  hire_id: 9n,
  name: "Hannah Kim",
  date: "2026-12-07",
  status: JoinLeaveStatus.Done,
  next: undefined,
  steps: mai.steps.map((s) => ({ ...s, state: StepState.Done })),
};
const rows = [mai, kevin, anh, hannah];

type Fn = ReturnType<typeof vi.fn>;
function fakeApi(list: JoinLeaveView[] = rows): JoinApi & { set_hr_task: Fn; review_hr_task: Fn; skip_hr_task: Fn; end_access_now: Fn; close_holding: Fn } {
  return {
    joining_leaving: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: list })),
    set_hr_task: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
    review_hr_task: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
    skip_hr_task: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
    end_access_now: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: 1 })),
    close_holding: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
  } as never;
}

test("counts, filters and groups follow boards 89 to 91", () => {
  expect(tiles(rows, NOW)).toEqual({ starting: 2, leaving: 1, stuck: 1, finished: 1 });
  expect(filterRows(rows, "open", "").map((p) => p.name)).toEqual(["Mai Pham", "Kevin Do", "Anh Le"]);
  expect(filterRows(rows, "stuck", "").map((p) => p.name)).toEqual(["Kevin Do"]);
  expect(filterRows(rows, "finished", "").map((p) => p.name)).toEqual(["Hannah Kim"]);
  expect(filterRows(rows, "open", "3").map((p) => p.name)).toEqual(["Mai Pham", "Anh Le"]);
  expect(phases(mai).map((p) => p.title)).toEqual(["join.phase.approval", "join.phase.app", "join.phase.checklist", "join.phase.firstDay"]);
  expect(rowKey(anh)).toBe("leave-60");
});

test("the list says who each person waits on, and a row opens their steps", async () => {
  const api = fakeApi();
  wrap(<JoiningLeavingScreen api={api} nowMs={NOW} />);
  const joining = await screen.findByRole("region", { name: "Joining" });
  expect(within(joining).getByText("Waiting on Mai Pham")).toBeInTheDocument();
  expect(within(joining).getByText("Stuck")).toBeInTheDocument();
  expect(within(joining).getByText("Starts Dec 21")).toBeInTheDocument();
  expect(within(joining).getByText("4 of 7")).toBeInTheDocument();
  expect(within(screen.getByRole("region", { name: "Leaving" })).getByText("Last day Dec 18")).toBeInTheDocument();
  expect(screen.queryByText("Hannah Kim")).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: /Stuck/ }));
  expect(screen.queryByText("Mai Pham")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /In progress/ }));

  fireEvent.click(screen.getByRole("button", { name: "Mai Pham" }));
  expect(screen.getByRole("heading", { name: "Mai Pham is joining Plano" })).toBeInTheDocument();
  const steps = screen.getByRole("region", { name: "Steps" });
  expect(within(steps).getByText("Email confirmed")).toBeInTheDocument();
  expect(within(steps).getByText("Getting into the app")).toBeInTheDocument();
  // A checklist item is ticked with the person page's own call.
  fireEvent.click(within(steps).getByRole("button", { name: "Mark done" }));
  await waitFor(() => expect(api.set_hr_task).toHaveBeenCalledWith(77n, true));
  fireEvent.click(screen.getByRole("button", { name: "Back to the list" }));
  expect(await screen.findByRole("region", { name: "Joining" })).toBeInTheDocument();
});

test("an empty list says what will show there", async () => {
  const api = { joining_leaving: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: [] })), set_hr_task: vi.fn() } as never;
  wrap(<JoiningLeavingScreen api={api} nowMs={NOW} />);
  expect(await screen.findByText(/Nobody is joining or leaving right now/)).toBeInTheDocument();
});

// #591: owners, due dates, review, skip and End access now.
const lan: JoinLeaveView = {
  ...mai,
  hire_id: 12n,
  person_id: 120n,
  name: "Lan Ho",
  status: JoinLeaveStatus.Stuck,
  next: 0,
  steps: [
    step("checklist", StepState.Late, WaitsOn.Manager, { who: "Tina Vo", task_id: 90n, item: "Equipment ready", due_date: "2026-12-15" }),
    step("checklist", StepState.Waiting, WaitsOn.Hr, { task_id: 91n, item: "Documents uploaded", needs_review: true, submitted: true }),
    step("checklist", StepState.Skipped, WaitsOn.Manager, { task_id: 92n, item: "Uniform", skip_reason: "Front desk" }),
    step("first_clock_in", StepState.Scheduled, WaitsOn.Person),
  ],
};
const bo: JoinLeaveView = {
  ...anh,
  person_id: 130n,
  name: "Bo Tran",
  steps: [
    step("last_day", StepState.Done, WaitsOn.Manager),
    step("shifts_removed", StepState.Done, WaitsOn.App, { count: 3 }),
    step("access_ends", StepState.Scheduled, WaitsOn.App),
    step("checklist", StepState.Waiting, WaitsOn.Hr, { task_id: 95n, item: "Final pay sent to payroll", rule: "tx_resigned" }),
  ],
};

test("a Tasks reminder's item opens the person it belongs to", () => {
  expect(rowOfItem([mai, lan], "91")).toBe("hire-12");
  expect(rowOfItem([mai, lan], "999")).toBeNull();
  expect(rowOfItem([mai], null)).toBeNull();
});

test("items show their due date, review and skip, and act through their menu", async () => {
  const api = fakeApi([lan]);
  window.history.replaceState(null, "", "/people/joining?item=90");
  wrap(<JoiningLeavingScreen api={api} nowMs={NOW} />);
  const steps = await screen.findByRole("region", { name: "Steps" });
  expect(within(steps).getByText(/Due Dec 15/)).toBeInTheDocument();
  expect(within(steps).getByText(/Waiting for HR to review/)).toBeInTheDocument();
  expect(within(steps).getByText(/Skipped: Front desk/)).toBeInTheDocument();
  expect(within(steps).getByText(/Marks onboarding done/)).toBeInTheDocument();

  // Approve the reviewed item.
  fireEvent.click(within(steps).getByRole("button", { name: "Approve" }));
  await waitFor(() => expect(api.review_hr_task).toHaveBeenCalledWith(91n, true));
  // Skip the late one, with a reason.
  fireEvent.click(within(steps).getAllByRole("button", { name: "Skip" })[0]);
  const form = screen.getByRole("form", { name: "Skip this item" });
  fireEvent.change(within(form).getByLabelText("Why it isn't needed"), { target: { value: "Has her own kit" } });
  fireEvent.click(within(form).getByRole("button", { name: "Skip" }));
  await waitFor(() => expect(api.skip_hr_task).toHaveBeenCalledWith(90n, "Has her own kit"));
  // A skipped item can be reopened.
  fireEvent.click(within(steps).getByRole("button", { name: "Undo" }));
  await waitFor(() => expect(api.set_hr_task).toHaveBeenCalledWith(92n, false));
  window.history.replaceState(null, "", "/");
});

test("a leaver shows removed shifts, the final pay rule, and End access now needs a reason", async () => {
  const api = fakeApi([bo]);
  window.history.replaceState(null, "", "/people/joining?open=leave-130");
  wrap(<JoiningLeavingScreen api={api} nowMs={NOW} />);
  const steps = await screen.findByRole("region", { name: "Steps" });
  expect(within(steps).getByText(/3 removed; the manager has a task to cover them/)).toBeInTheDocument();
  expect(within(steps).getByText(/Texas: they resigned/)).toBeInTheDocument();

  const end = screen.getByRole("region", { name: "End access now" });
  fireEvent.click(within(end).getByRole("button", { name: "End access now" }));
  expect(within(end).getByRole("button", { name: "End access now" })).toBeDisabled();
  fireEvent.change(within(end).getByLabelText("Why now"), { target: { value: "Asked to leave today" } });
  fireEvent.click(within(end).getByRole("button", { name: "End access now" }));
  await waitFor(() => expect(api.end_access_now).toHaveBeenCalledWith(130n, "Asked to leave today"));
  expect(await screen.findByText(/1 roles you can't end went to the owner/)).toBeInTheDocument();
  window.history.replaceState(null, "", "/");
});

test("each held item is its own hand-back row, closed from its menu (#586)", async () => {
  const leaver: JoinLeaveView = {
    ...bo,
    steps: [
      step("last_day", StepState.Done, WaitsOn.Manager),
      step("hand_back", StepState.Waiting, WaitsOn.Manager, { who: "Tina Vo", holding_id: 61n, item: "Front door key", item_kind: "key", due_date: "2026-12-18" }),
      step("hand_back", StepState.Done, WaitsOn.Manager, { who: "Tina Vo", holding_id: 62n, item: "Supplies card", item_kind: "card", outcome: "written_off", skip_reason: "Lost" }),
    ],
  };
  const api = fakeApi([leaver]);
  window.history.replaceState(null, "", "/people/joining?open=leave-130");
  wrap(<JoiningLeavingScreen api={api} nowMs={NOW} />);
  const steps = await screen.findByRole("region", { name: "Steps" });
  expect(within(steps).getByText("Hand back Front door key")).toBeInTheDocument();
  expect(within(steps).getByText(/Written off/)).toBeInTheDocument();
  fireEvent.click(within(steps).getByRole("button", { name: "Returned" }));
  await waitFor(() => expect(api.close_holding).toHaveBeenCalledWith(61n, "Returned", null));
  // Write off asks what happened.
  fireEvent.click(within(steps).getByRole("button", { name: "Write off" }));
  const form = screen.getByRole("form", { name: "Write off Front door key" });
  fireEvent.change(within(form).getByLabelText("What happened"), { target: { value: "Lost on the bus" } });
  fireEvent.click(within(form).getByRole("button", { name: "Write off" }));
  await waitFor(() => expect(api.close_holding).toHaveBeenCalledWith(61n, "WriteOff", "Lost on the bus"));
  window.history.replaceState(null, "", "/");
});
