import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import type { JobTitleView, NodeView, TrainingProgramView, TrainingSummaryView } from "../bindings/organization/organization";
import { HrDocKind, NodeKindKey, TrainingStepKind } from "../bindings/organization/enums";
import { blankStep, ProgramBuilder, ProgramsTab, PublishDialog, totalMinutes, videoLinkOk, type TrainingApi } from "./Training";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(Ok: T) => ({ __kind__: "Ok" as const, Ok });
const NOW = new Date(2026, 11, 16, 12).getTime();
const node = (id: bigint, kind: NodeKindKey, name: string): NodeView => ({ id, kind, name, time_zone: "America/Chicago", archived: false });
const nodes = [node(2n, NodeKindKey.LegalEntity, "Lotus Petal Nails & Spa LLC"), node(3n, NodeKindKey.Location, "Plano"), node(4n, NodeKindKey.Location, "Frisco")];
const titles = [{ id: 7n, name: "Nail technician", archived: false }] as JobTitleView[];
const none = () => ({ companies: new BigUint64Array(), places: new BigUint64Array(), job_titles: new BigUint64Array() });

const tools: TrainingSummaryView = {
  id: 1n,
  title: "Tool cleaning and disinfection",
  status: "published",
  live_version: 3,
  has_draft: false,
  audience_label: "Plano, Frisco",
  steps: 6,
  minutes: 20,
  due_new_days: 7,
  repeat_months: 12,
  assigned: 21,
  done: 18,
  late: 2,
  can_edit: true,
};
const frontDesk: TrainingSummaryView = {
  ...tools,
  id: 2n,
  title: "Front desk: booking and checkout",
  live_version: 1,
  assigned: 3,
  done: 2,
  late: 0,
  repeat_months: undefined,
  made_by_manager: "Tina Vo",
  can_edit: false,
};
const gel: TrainingSummaryView = { ...tools, id: 3n, title: "Gel-X extensions", status: "draft", live_version: 0, assigned: 0, done: 0, late: 0 };

function fakeApi(over: Record<string, unknown> = {}) {
  const program: TrainingProgramView = {
    id: 1n,
    status: "published",
    live_version: 3,
    draft_version: 4,
    plan: {
      title: "Tool cleaning and disinfection",
      audience: { ...none(), places: BigUint64Array.from([3n, 4n]) },
      due_new_days: 7,
      repeat_months: 12,
      steps: [{ ...blankStep(TrainingStepKind.Read), title: "Why we disinfect", body: "Clean tools protect everyone.", minutes: 2 }],
    },
    audience_label: "Plano, Frisco",
    reach: 21,
    can_edit: true,
    updated_at_ns: 1n,
  };
  const base = {
    training_programs: vi.fn(async () => okv([tools, frontDesk, gel])),
    training_templates: vi.fn(async () => okv([{ key: "tools", title: "Tool cleaning and disinfection" }])),
    training_from_template: vi.fn(async () => okv(9n)),
    training_program: vi.fn(async () => okv(program)),
    training_reach: vi.fn(async () => okv(21)),
    save_training_program: vi.fn(async () => okv(1n)),
    training_publish_preview: vi.fn(async () =>
      okv({
        version: 4,
        first: false,
        reach: 21,
        finished: 18,
        working: 3,
        groups: [
          { label: "Plano", count: 12 },
          { label: "Frisco", count: 9 },
        ],
        due_now: "2026-12-31",
      }),
    ),
    publish_training_program: vi.fn(async () => okv(21)),
    archive_training_program: vi.fn(async () => okv(null)),
    hr_docs: vi.fn(async () =>
      okv([
        {
          id: 11n,
          company_id: 2n,
          name: "Cleaning rules",
          kind: HrDocKind.Sign,
          archived: false,
          title_ids: new BigUint64Array(),
          latest: { id: 21n, version: 1n, body: "I follow the cleaning rules.", sha256: "a".repeat(64), published_at_ns: 1n },
          people: 3,
          done: 1,
        },
        { id: 12n, company_id: 2n, name: "Photo ID", kind: HrDocKind.Upload, archived: false, title_ids: new BigUint64Array(), latest: undefined, people: 3, done: 0 },
        { id: 13n, company_id: 2n, name: "Draft policy", kind: HrDocKind.Sign, archived: false, title_ids: new BigUint64Array(), latest: undefined, people: 0, done: 0 },
      ]),
    ),
  };
  return { ...base, ...over } as typeof base;
}
const asApi = (a: ReturnType<typeof fakeApi>) => a as unknown as TrainingApi;

test("video links are YouTube or Vimeo over https only", () => {
  expect(videoLinkOk("https://www.youtube.com/watch?v=x")).toBe(true);
  expect(videoLinkOk("https://youtu.be/x")).toBe(true);
  expect(videoLinkOk("https://vimeo.com/1")).toBe(true);
  expect(videoLinkOk("http://youtube.com/x")).toBe(false);
  expect(videoLinkOk("https://youtube.com.evil.example/x")).toBe(false);
  expect(totalMinutes([blankStep(TrainingStepKind.Read), blankStep(TrainingStepKind.Quiz)])).toBe(8);
});

test("the Programs list shows done counts, late people, drafts and who made it", async () => {
  wrap(<ProgramsTab api={asApi(fakeApi())} onOpen={() => {}} />);
  const row = (await screen.findByRole("rowheader", { name: /Tool cleaning/ })).closest("tr")!;
  expect(within(row).getByText("18 of 21")).toBeTruthy();
  expect(within(row).getByText("2 late")).toBeTruthy();
  expect(within(row).getByText(/7 days after start · every 12 months/)).toBeTruthy();
  expect(within(row).getByText("v3")).toBeTruthy();
  const desk = screen.getByRole("rowheader", { name: /Front desk/ }).closest("tr")!;
  expect(within(desk).getByText("by Tina Vo")).toBeTruthy();
  expect(within(desk).getByRole("button", { name: "View" })).toBeTruthy();
  const draft = screen.getByRole("rowheader", { name: /Gel-X/ }).closest("tr")!;
  expect(within(draft).getByText("Not published")).toBeTruthy();
  expect(screen.getByText("1 drafts")).toBeTruthy();
});

test("using a template opens the new draft", async () => {
  const api = fakeApi();
  const onOpen = vi.fn();
  wrap(<ProgramsTab api={asApi(api)} onOpen={onOpen} />);
  fireEvent.click(await screen.findByRole("button", { name: "Use the template Tool cleaning and disinfection" }));
  await waitFor(() => expect(onOpen).toHaveBeenCalledWith(9n));
  expect(api.training_from_template).toHaveBeenCalledWith("tools");
});

test("building a new program: steps, a quiz, who it's for, then save", async () => {
  const api = fakeApi({ save_training_program: vi.fn(async () => okv(5n)) });
  const onSaved = vi.fn();
  wrap(<ProgramBuilder api={asApi(api)} id={null} nodes={nodes} titles={titles} nowMs={NOW} onSaved={onSaved} onClose={() => {}} />);
  fireEvent.change(screen.getByLabelText("Program name"), { target: { value: "Chemical safety" } });
  fireEvent.click(screen.getByRole("button", { name: "Read" }));
  fireEvent.change(screen.getByLabelText("Step title"), { target: { value: "Reading a label" } });
  fireEvent.change(screen.getByLabelText("Text"), { target: { value: "Read the label first." } });
  fireEvent.click(screen.getByRole("button", { name: "Quiz" }));
  fireEvent.change(screen.getByLabelText("Question 1"), { target: { value: "Where is first aid?" } });
  fireEvent.change(screen.getByLabelText("Answer 1"), { target: { value: "On the label" } });
  fireEvent.change(screen.getByLabelText("Answer 2"), { target: { value: "Nowhere" } });
  fireEvent.click(screen.getByLabelText("Plano"));
  await waitFor(() => expect(api.training_reach).toHaveBeenLastCalledWith(expect.objectContaining({ places: BigUint64Array.from([3n]) })));
  expect(await screen.findByText("21 people today.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Save draft" }));
  await waitFor(() => expect(onSaved).toHaveBeenCalledWith(5n, false));
  const [id, plan] = api.save_training_program.mock.calls[0] as unknown as [null, { title: string; steps: { kind: TrainingStepKind; questions: { prompt: string; right: number }[] }[] }];
  expect(id).toBeNull();
  expect(plan.title).toBe("Chemical safety");
  expect(plan.steps.map((s) => s.kind)).toEqual([TrainingStepKind.Read, TrainingStepKind.Quiz]);
  expect(plan.steps[1].questions[0]).toEqual(expect.objectContaining({ prompt: "Where is first aid?", right: 0 }));
});

test("a Sign step picks a published onboarding document and shows its text (#645)", async () => {
  const api = fakeApi();
  const onSaved = vi.fn();
  wrap(<ProgramBuilder api={asApi(api)} id={null} nodes={nodes} titles={titles} nowMs={NOW} onSaved={onSaved} onClose={() => {}} />);
  fireEvent.change(screen.getByLabelText("Program name"), { target: { value: "Cleaning rules" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign" }));
  await waitFor(() => expect(api.hr_docs).toHaveBeenCalledWith(2n));
  const pick = screen.getByLabelText("Document to sign") as HTMLSelectElement;
  await waitFor(() =>
    expect(
      within(pick)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["Pick a document", "Cleaning rules"]),
  );
  fireEvent.change(pick, { target: { value: "11" } });
  expect(screen.getByText("I follow the cleaning rules.")).toBeTruthy();
  expect((screen.getByLabelText("Step title") as HTMLInputElement).value).toBe("Sign Cleaning rules");
  fireEvent.click(screen.getByRole("button", { name: "Save draft" }));
  await waitFor(() => expect(onSaved).toHaveBeenCalled());
  const [, plan] = api.save_training_program.mock.calls[0] as unknown as [null, { steps: { kind: TrainingStepKind; doc_id?: bigint }[] }];
  expect(plan.steps[0]).toEqual(expect.objectContaining({ kind: TrainingStepKind.Read, doc_id: 11n }));
});

test("a Watch step warns about links that aren't YouTube or Vimeo", () => {
  wrap(<ProgramBuilder api={asApi(fakeApi())} id={null} nodes={nodes} titles={titles} nowMs={NOW} onSaved={() => {}} onClose={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Watch" }));
  fireEvent.change(screen.getByLabelText("YouTube or Vimeo link"), { target: { value: "https://example.com/v.mp4" } });
  expect(screen.getByText(/Use a YouTube or Vimeo link/)).toBeTruthy();
});

test("a program someone can't edit opens read-only", async () => {
  const api = fakeApi();
  api.training_program = vi.fn(async () => okv({ ...(await fakeApi().training_program()).Ok, can_edit: false }));
  wrap(<ProgramBuilder api={asApi(api)} id={2n} nodes={nodes} titles={titles} nowMs={NOW} onSaved={() => {}} onClose={() => {}} />);
  expect(await screen.findByText(/can see this program but not change it/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Save draft" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Read" })).toBeNull();
});

test("Publish saves the draft, then the dialog offers a small fix or everyone again", async () => {
  const api = fakeApi();
  const onClose = vi.fn();
  wrap(<ProgramBuilder api={asApi(api)} id={1n} nodes={nodes} titles={titles} nowMs={NOW} onSaved={() => {}} onClose={onClose} />);
  expect(await screen.findByText(/Draft of version 4 · version 3 is live for 21 people/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Publish…" }));
  await waitFor(() => expect(api.save_training_program).toHaveBeenCalledWith(1n, expect.anything()));
  const dialog = await screen.findByRole("dialog", { name: "Publish version 4" });
  expect(within(dialog).getByText("Goes to 21 people")).toBeTruthy();
  expect(within(dialog).getByText("Plano · 12")).toBeTruthy();
  expect(within(dialog).getByText(/The 18 people who finished keep it. The 3 still working/)).toBeTruthy();
  fireEvent.click(within(dialog).getByLabelText(/Everyone does it again/));
  fireEvent.click(within(dialog).getByRole("button", { name: "Publish to 21 people" }));
  await waitFor(() => expect(api.publish_training_program).toHaveBeenCalledWith(1n, true, true));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
});

test("the first publish has no what-changed choice and can go out without notifications", async () => {
  const api = fakeApi({ training_publish_preview: vi.fn(async () => okv({ version: 1, first: true, reach: 5, finished: 0, working: 0, groups: [], due_now: "2026-12-30" })) });
  wrap(<PublishDialog api={asApi(api)} id={3n} title="Gel-X extensions" onClose={() => {}} onPublished={() => {}} />);
  const dialog = await screen.findByRole("dialog", { name: "Publish version 1" });
  expect(within(dialog).queryByText("Small fix")).toBeNull();
  fireEvent.click(within(dialog).getByLabelText("One email and one phone notification each"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Publish to 5 people" }));
  await waitFor(() => expect(api.publish_training_program).toHaveBeenCalledWith(3n, false, false));
});

test("a publish that fails says why", async () => {
  const api = fakeApi({ publish_training_program: vi.fn(async () => ({ __kind__: "Err" as const, Err: { __kind__: "Invalid" as const, Invalid: "nobody matches who it's for" } })) });
  wrap(<PublishDialog api={asApi(api)} id={1n} title="Tools" onClose={() => {}} onPublished={() => {}} />);
  fireEvent.click(await screen.findByRole("button", { name: "Publish to 21 people" }));
  expect(await screen.findByRole("alert")).toBeTruthy();
});
