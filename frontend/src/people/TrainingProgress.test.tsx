import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { NodeKindKey, TrainingCellStatus, type NodeView, type TrainingCellView, type TrainingGridView } from "../bindings/organization/organization";
import { ProgressTab, cellText, type ProgressApi } from "./TrainingProgress";
import { translate, type MessageKey } from "../i18n";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(Ok: T) => ({ __kind__: "Ok" as const, Ok });
const t = (k: MessageKey, v?: Record<string, string>) => translate("en", k, v);

const nodes: NodeView[] = [
  { id: 3n, kind: NodeKindKey.Location, name: "Plano", time_zone: "America/Chicago", archived: false },
  { id: 4n, kind: NodeKindKey.Location, name: "Frisco", time_zone: "America/Chicago", archived: false },
];
const cell = (status: TrainingCellStatus, over: Partial<TrainingCellView> = {}): TrainingCellView => ({
  program_id: 1n,
  copy_id: 9n,
  status,
  date: "2026-12-12",
  steps: 4,
  steps_done: 2,
  late_days: 4,
  version: 1,
  ...over,
});

const grid: TrainingGridView = {
  place_id: 3n,
  columns: [
    { program_id: 1n, title: "Tool cleaning", repeat_months: 12 },
    { program_id: 2n, title: "Front desk", repeat_months: undefined },
  ],
  rows: [
    { person_id: 1n, name: "Kim Dang", job_title: "Nail technician", starts: undefined, cells: [cell(TrainingCellStatus.SignOff), cell(TrainingCellStatus.NotNeeded, { program_id: 2n })] },
    {
      person_id: 2n,
      name: "Jessica Lam",
      job_title: "Nail technician",
      starts: undefined,
      cells: [cell(TrainingCellStatus.Late), cell(TrainingCellStatus.Done, { program_id: 2n, date: "2026-08-01" })],
    },
  ],
  sign_offs: [
    { copy_id: 9n, step: 4, person: "Kim Dang", program: "Tool cleaning", step_title: "Disinfect a full set of tools", steps_done: 4, steps: 6, quiz_score: 5, quiz_questions: 5, can_sign: true },
  ],
  locked: [{ copy_id: 10n, step: 3, person: "Anh Le", program: "Tool cleaning", tries: 3 }],
  late: [{ copy_id: 11n, person: "Jessica Lam", program: "Tool cleaning", due_date: "2026-12-12", expired: false, late_days: 4, reminded: false }],
};

function fakeApi(places: bigint[] = [3n]) {
  return {
    training_places: vi.fn(async () => okv(BigUint64Array.from(places))),
    training_progress: vi.fn(async () => okv(grid)),
    sign_off_training: vi.fn(async () => okv(null)),
    training_not_yet: vi.fn(async () => okv(null)),
    reset_training_quiz: vi.fn(async () => okv(null)),
    remind_training: vi.fn(async () => okv(null)),
    training_progress_csv: vi.fn(async () => okv("Person\n")),
  };
}
const asApi = (a: ReturnType<typeof fakeApi>) => a as unknown as ProgressApi;

test("cells read like board 112", () => {
  expect(cellText(cell(TrainingCellStatus.Late), t)).toBe("Late 4 days");
  expect(cellText(cell(TrainingCellStatus.InProgress), t)).toBe("2 of 4");
  expect(cellText(cell(TrainingCellStatus.Done, { date: "2026-02-09" }), t)).toBe("Done Feb 9");
  expect(cellText(cell(TrainingCellStatus.Expired, { date: "2026-12-02" }), t)).toBe("Expired Dec 2");
  expect(cellText(cell(TrainingCellStatus.NotNeeded), t)).toBe("Not needed");
});

test("shows the grid, the sign-off waiting and who is late", async () => {
  wrap(<ProgressTab api={asApi(fakeApi())} nodes={nodes} />);
  expect(await screen.findByText("Tool cleaning (every 12 months)")).toBeTruthy();
  expect(screen.getByText("Sign-off")).toBeTruthy();
  expect(screen.getByText("Done Aug 1")).toBeTruthy();
  expect(screen.getByText("Who has done what at Plano, and what waits on you")).toBeTruthy();
  expect(screen.getByText(/Disinfect a full set of tools. Steps 4 of 6 done. Quiz 5 of 5/)).toBeTruthy();
  expect(screen.queryByRole("combobox")).toBeNull();
});

test("signs off with a note", async () => {
  const api = fakeApi();
  wrap(<ProgressTab api={asApi(api)} nodes={nodes} />);
  fireEvent.change(await screen.findByLabelText("Note (optional)"), { target: { value: "Watched on Dec 16, all good" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign off" }));
  await waitFor(() => expect(api.sign_off_training).toHaveBeenCalledWith(9n, 4, "Watched on Dec 16, all good"));
});

test("lets someone try a quiz again and reminds the late", async () => {
  const api = fakeApi();
  wrap(<ProgressTab api={asApi(api)} nodes={nodes} />);
  fireEvent.click(await screen.findByRole("button", { name: "Let them try again" }));
  await waitFor(() => expect(api.reset_training_quiz).toHaveBeenCalledWith(10n, 3));
  fireEvent.click(screen.getByRole("button", { name: "Remind" }));
  await waitFor(() => expect(api.remind_training).toHaveBeenCalledWith(11n));
});

test("HR with two places picks one", async () => {
  const api = fakeApi([3n, 4n]);
  wrap(<ProgressTab api={asApi(api)} nodes={nodes} />);
  fireEvent.change(await screen.findByRole("combobox"), { target: { value: "4" } });
  await waitFor(() => expect(api.training_progress).toHaveBeenLastCalledWith(4n));
});

test("someone who manages no place sees why", async () => {
  wrap(<ProgressTab api={asApi(fakeApi([]))} nodes={nodes} />);
  expect(await screen.findByText(/don't manage any place/)).toBeTruthy();
});
