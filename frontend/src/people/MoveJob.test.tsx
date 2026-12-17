import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { NodeKindKey, PayTypeKey, type JobView, type MovePlanView, type MoveView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { JobMove, moveFromLink, movePlaces, nextMonday, PersonMoves, placeParts, roleKey, type MoveApi } from "./MoveJob";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

const tz = "America/Chicago";
const nodes: NodeView[] = [
  { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: tz, archived: false },
  { id: 2n, kind: NodeKindKey.LegalEntity, name: "Lotus Petal", parent_id: 1n, time_zone: tz, archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Plano", parent_id: 2n, legal_entity_id: 2n, time_zone: tz, archived: false },
  { id: 4n, kind: NodeKindKey.Location, name: "Frisco", parent_id: 2n, legal_entity_id: 2n, time_zone: tz, archived: false },
  { id: 5n, kind: NodeKindKey.LegalEntity, name: "Golden Crumb", parent_id: 1n, time_zone: tz, archived: false },
  { id: 6n, kind: NodeKindKey.Location, name: "Deep Ellum", parent_id: 5n, legal_entity_id: 5n, time_zone: tz, archived: false },
  { id: 7n, kind: NodeKindKey.Location, name: "Closed", parent_id: 5n, legal_entity_id: 5n, time_zone: tz, archived: true },
];
const job: JobView = {
  id: 40n,
  person_id: 9n,
  company_id: 2n,
  location_id: 3n,
  title_archived: false,
  pay_type: PayTypeKey.Hourly,
  start_date: "2026-09-02",
  current: true,
  manager_id: 8n,
  manager_name: "Tina",
};
const mai: PersonView = { id: 9n, can_manage: true, jobs: [job], display_name: "Mai" };
const tina: PersonView = { id: 8n, can_manage: true, jobs: [], display_name: "Tina" };
const kevin: PersonView = { id: 10n, can_manage: true, jobs: [], display_name: "Kevin" };

const plan: MovePlanView = {
  person_id: 9n,
  from_place: 3n,
  to_place: 4n,
  last_day: "2026-12-20",
  first_day: "2026-12-21",
  moves_at_ns: 0n,
  time_zone: tz,
  new_employer: false,
  access_moving: ["staff"],
  access_left: [],
  shifts_removed: 2,
  claims_waiting: 0,
  old_manager_id: 8n,
  items_held: ["Front door key"],
};

function fakeApi(over: Partial<MoveApi> = {}): MoveApi {
  return {
    preview_move: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: plan })),
    move_person: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: 1n })),
    cancel_move: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
    person_moves: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: [] as MoveView[] })),
    ...over,
  } as unknown as MoveApi;
}

test("helpers: next Monday, places, links and role names", () => {
  expect(nextMonday(new Date(2026, 11, 16))).toBe("2026-12-21"); // a Wednesday
  expect(nextMonday(new Date(2026, 11, 21))).toBe("2026-12-28"); // a Monday moves a week on
  expect(movePlaces(nodes, job).map((n) => n.name)).toEqual(["Lotus Petal", "Frisco", "Golden Crumb", "Deep Ellum"]);
  expect(placeParts(nodes[3])).toEqual({ company_id: 2n, location_id: 4n });
  expect(placeParts(nodes[4])).toEqual({ company_id: 5n });
  expect(moveFromLink("?person=9&move=40&to=4&day=2026-12-21")).toEqual({ person: 9n, job: 40n, to: 4n, day: "2026-12-21" });
  expect(moveFromLink("?person=9")).toBeUndefined();
  expect(moveFromLink("?person=9&move=40&day=not-a-day")?.day).toBeUndefined();
  expect(roleKey("location_manager")).toBe("role.LocationManager");
});

test("HR picks the new place and day, sees what happens, and schedules the move", async () => {
  const api = fakeApi();
  const onChanged = vi.fn(async () => {});
  wrap(<JobMove api={api} person={mai} job={job} nodes={nodes} titles={[]} managers={[tina, kevin]} onChanged={onChanged} />);
  fireEvent.click(screen.getByRole("button", { name: "Move to another place" }));
  fireEvent.change(screen.getByLabelText("New place"), { target: { value: "4" } });
  fireEvent.change(screen.getByLabelText("First day there"), { target: { value: "2026-12-21" } });
  fireEvent.change(screen.getByLabelText("Manager"), { target: { value: "10" } });
  expect(await screen.findByText(/same moment it starts at Frisco/)).toBeInTheDocument();
  expect(screen.getByText("Access that moves: Staff.")).toBeInTheDocument();
  expect(screen.getByText(/Tina stops seeing them in the Plano team/)).toBeInTheDocument();
  expect(screen.getByText(/2 planned shifts at Plano/)).toBeInTheDocument();
  expect(screen.getByText(/Holds at Plano: Front door key/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText(/Reason/), { target: { value: "Weekends" } });
  fireEvent.click(screen.getByRole("button", { name: "Schedule move" }));
  await waitFor(() => expect(onChanged).toHaveBeenCalled());
  expect(api.move_person).toHaveBeenCalledWith(expect.objectContaining({ job_id: 40n, company_id: 2n, location_id: 4n, first_day: "2026-12-21", manager_id: 10n, reason: "Weekends" }));
});

test("an Ask link opens the form filled in, and a refused move says why", async () => {
  const api = fakeApi({
    preview_move: vi.fn(async () => ({ __kind__: "Err" as const, Err: { __kind__: "Invalid" as const, Invalid: "the first day can't be in the past" } })) as unknown as MoveApi["preview_move"],
  });
  wrap(<JobMove api={api} person={mai} job={job} nodes={nodes} titles={[]} managers={[]} start={{ to: 6n, day: "2026-12-01" }} onChanged={async () => {}} />);
  expect(screen.getByLabelText("New place")).toHaveValue("6");
  expect(await screen.findByText(/can't be in the past/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Schedule move" })).toBeDisabled();
});

test("no Move button for people who can't manage, or a job that already ends", () => {
  const api = fakeApi();
  const { container } = wrap(
    <>
      <JobMove api={api} person={{ ...mai, can_manage: false }} job={job} nodes={nodes} titles={[]} managers={[]} onChanged={async () => {}} />
      <JobMove api={api} person={mai} job={{ ...job, end_date: "2026-12-31" }} nodes={nodes} titles={[]} managers={[]} onChanged={async () => {}} />
    </>,
  );
  expect(container).toBeEmptyDOMElement();
});

test("a move still to come shows with Cancel; past ones read as history", async () => {
  const base = { person_id: 9n, from_job_id: 40n, from_place: 3n, moves_at_ns: 0n, cancelled: false, recorded_by: "hr", recorded_at_ns: 0n };
  const moves: MoveView[] = [
    { ...base, id: 2n, to_job_id: 41n, to_place: 4n, first_day: "2026-12-21", can_cancel: true, reason: "Weekends" },
    { ...base, id: 1n, to_job_id: 39n, to_place: 3n, first_day: "2026-10-01", can_cancel: false },
    { ...base, id: 0n, to_place: 6n, first_day: "2026-09-01", can_cancel: false, cancelled: true },
  ];
  const api = fakeApi({ person_moves: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: moves })) as unknown as MoveApi["person_moves"] });
  const onChanged = vi.fn(async () => {});
  wrap(<PersonMoves api={api} person={mai} nodes={nodes} onChanged={onChanged} />);
  expect(await screen.findByText("Moving to Frisco on Dec 21, 2026")).toBeInTheDocument();
  expect(screen.getByText("Weekends")).toBeInTheDocument();
  expect(screen.getByText("Moved from Plano to Plano on Oct 1, 2026")).toBeInTheDocument();
  expect(screen.queryByText(/Deep Ellum/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel move" }));
  await waitFor(() => expect(onChanged).toHaveBeenCalled());
  expect(api.cancel_move).toHaveBeenCalledWith(2n);
});
