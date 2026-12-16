import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { JoinLeaveStatus, StepState, WaitsOn, type JoinLeaveStep, type JoinLeaveView } from "../bindings/organization/organization";
import { filterRows, JoiningLeavingScreen, phases, rowKey, tiles, type JoinApi } from "./JoiningLeaving";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

// 2026-12-16, noon local.
const NOW = new Date(2026, 11, 16, 12).getTime();

const step = (key: string, state: StepState, waits_on: WaitsOn, more: Partial<JoinLeaveStep> = {}): JoinLeaveStep => ({ key, state, waits_on, count: 0, ...more });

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

function fakeApi(): JoinApi & { set_hr_task: ReturnType<typeof vi.fn> } {
  return {
    joining_leaving: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: rows })),
    set_hr_task: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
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
