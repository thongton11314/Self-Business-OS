import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { TrainingStepKind, TrainingStepState, type MyTrainingView, type TrainingCopyView, type TrainingStaffStep } from "../bindings/organization/organization";
import { MyTrainingCard, MyTrainingScreen, copyPath, currentStep, dueFirst, finished } from "./MyTraining";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(Ok: T) => ({ __kind__: "Ok" as const, Ok });

const mine = (over: Partial<MyTrainingView>): MyTrainingView => ({
  id: 1n,
  program_id: 1n,
  title: "Tool cleaning and disinfection",
  due_date: "2026-12-12",
  late_days: 4,
  steps: 6,
  steps_done: 3,
  minutes: 40,
  completed_at_ns: undefined,
  ...over,
});

const step = (over: Partial<TrainingStaffStep>): TrainingStaffStep => ({
  kind: TrainingStepKind.Read,
  title: "Why we disinfect",
  body: "Germs spread.",
  file_id: undefined,
  url: undefined,
  minutes: 5,
  pass_mark: 0,
  max_tries: 0,
  questions: [],
  state: TrainingStepState.Done,
  tries: 0,
  score: undefined,
  ...over,
});

const quiz = step({
  kind: TrainingStepKind.Quiz,
  title: "Check what you learned",
  body: "",
  pass_mark: 2,
  max_tries: 3,
  state: TrainingStepState.Now,
  questions: [
    { prompt: "What do you do with a used file?", answers: ["Put it back", "Throw it away"] },
    { prompt: "How long do tools soak?", answers: ["A quick dip", "The label's time"] },
  ],
});

const copy: TrainingCopyView = {
  id: 1n,
  title: "Tool cleaning and disinfection",
  version: 1,
  due_date: "2026-12-12",
  late_days: 4,
  steps: [step({}), quiz, step({ kind: TrainingStepKind.Show, title: "Disinfect a full set", state: TrainingStepState.Later })],
  sign_off_by: ["Tina Vo"],
  on_clock: true,
  completed_at_ns: undefined,
};

function fakeApi(c: TrainingCopyView = copy, list: MyTrainingView[] = [mine({})]) {
  return {
    my_training: vi.fn(async () => okv(list)),
    training_copy: vi.fn(async () => okv(c)),
    training_step_done: vi.fn(async () => okv(c)),
    answer_training_quiz: vi.fn(async () =>
      okv({ score: 1, passed: false, tries_left: 2 as number | undefined, locked: false, copy: { ...c, steps: c.steps.map((s, i) => (i === 1 ? { ...s, tries: 1 } : s)) } }),
    ),
    sign_training_step: vi.fn(async () => okv(c)),
    signed_hr_doc_pdf: vi.fn(async () => okv(new Uint8Array([37, 80, 68, 70]))),
  };
}

describe("my training lists", () => {
  it("puts the latest late copy first and keeps finished ones apart", () => {
    const list = [mine({ id: 1n, late_days: 0, due_date: "2027-01-05" }), mine({ id: 2n, late_days: 4 }), mine({ id: 3n, completed_at_ns: 5n }), mine({ id: 4n, completed_at_ns: 9n })];
    expect(dueFirst(list).map((c) => c.id)).toEqual([2n, 1n]);
    expect(finished(list).map((c) => c.id)).toEqual([4n, 3n]);
    expect(copyPath(7n)).toBe("/me/training?copy=7");
  });

  it("opens the step to do now, or the one that's stuck", () => {
    expect(currentStep(copy)).toBe(1);
    const stuck = { ...copy, steps: copy.steps.map((s) => (s.kind === TrainingStepKind.Quiz ? { ...s, state: TrainingStepState.Locked } : s)) };
    expect(currentStep(stuck)).toBe(1);
  });
});

describe("Today card", () => {
  it("shows training due with Continue and the days late", async () => {
    wrap(<MyTrainingCard api={fakeApi()} />);
    expect(await screen.findByText("Training due")).toBeTruthy();
    expect(screen.getByText("1 late")).toBeTruthy();
    expect(screen.getByText(/4 days late/)).toBeTruthy();
    expect(screen.getByText("3 of 6 steps done")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Continue" }).getAttribute("href")).toBe("/me/training?copy=1");
  });

  it("shows nothing when there's no training", async () => {
    const api = fakeApi(copy, []);
    const { container } = wrap(<MyTrainingCard api={api} />);
    await waitFor(() => expect(api.my_training).toHaveBeenCalled());
    expect(container.textContent).toBe("");
  });

  it("lists finished programs with See all", async () => {
    wrap(<MyTrainingCard api={fakeApi(copy, [mine({ id: 3n, title: "Company rules", completed_at_ns: 1_700_000_000_000_000_000n })])} />);
    expect(await screen.findByText("✓ Company rules")).toBeTruthy();
    expect(screen.getByRole("link", { name: "See all" }).getAttribute("href")).toBe("/me/training");
    expect(screen.queryByText("Training due")).toBeNull();
  });
});

describe("step player", () => {
  beforeEach(() => window.history.replaceState(null, "", "/me/training?copy=1"));

  it("asks one question at a time and sends the answers, never seeing the right ones", async () => {
    const api = fakeApi();
    wrap(<MyTrainingScreen api={api} />);
    expect(await screen.findByText("What do you do with a used file?")).toBeTruthy();
    expect(screen.getByText(/Question 1 of 2 · try 1 of 3/)).toBeTruthy();
    expect(screen.getByText(/You need 2 of 2 to pass/)).toBeTruthy();
    const next = screen.getByRole("button", { name: "Next question" }) as HTMLButtonElement;
    expect(next.disabled).toBe(true);
    fireEvent.click(screen.getByLabelText("Throw it away"));
    fireEvent.click(next);
    fireEvent.click(screen.getByLabelText("A quick dip"));
    fireEvent.click(screen.getByRole("button", { name: "Check answers" }));
    await waitFor(() => expect(api.answer_training_quiz).toHaveBeenCalled());
    const [id, at, answers] = api.answer_training_quiz.mock.calls[0] as unknown as [bigint, number, Uint32Array];
    expect([id, at, Array.from(answers)]).toEqual([1n, 1, [1, 0]]);
    expect(await screen.findByText("1 right. Not enough to pass yet. 2 tries left.")).toBeTruthy();
  });

  it("shows every step with its state and who signs off", async () => {
    wrap(<MyTrainingScreen api={fakeApi()} />);
    expect(await screen.findByText("All steps")).toBeTruthy();
    expect(screen.getByText("Read · done")).toBeTruthy();
    expect(screen.getByText("Quiz · now")).toBeTruthy();
    expect(screen.getByText(/Show a manager · later · Tina Vo signs off/)).toBeTruthy();
    expect(screen.getByText("Step 2 of 3 · you can stop and pick up here later")).toBeTruthy();
  });

  it("marks a reading step done", async () => {
    const reading = { ...copy, on_clock: false, steps: [step({ state: TrainingStepState.Now }), quiz] };
    const api = fakeApi(reading);
    wrap(<MyTrainingScreen api={api} />);
    fireEvent.click(await screen.findByRole("button", { name: "I've done this step" }));
    await waitFor(() => expect(api.training_step_done).toHaveBeenCalledWith(1n, 0));
    expect(screen.getByText(/minutes go on your timesheet/)).toBeTruthy();
  });

  it("explains a locked quiz and a waiting sign-off", async () => {
    const locked = { ...copy, steps: [step({}), { ...quiz, state: TrainingStepState.Locked, tries: 3 }] };
    wrap(<MyTrainingScreen api={fakeApi(locked)} />);
    expect(await screen.findByText(/used all your tries/)).toBeTruthy();
  });

  it("goes back to the list", async () => {
    wrap(<MyTrainingScreen api={fakeApi(copy, [mine({})])} />);
    fireEvent.click(await screen.findByRole("button", { name: /My training/ }));
    expect(await screen.findByRole("heading", { name: "My training" })).toBeTruthy();
    expect(window.location.search).toBe("");
  });

  it("signs a Sign step with I agree and a typed name, then shows it signed", async () => {
    const doc = {
      doc_id: 4n,
      name: "Cleaning rules",
      version: 2,
      body: "I follow the cleaning rules.",
      sha256: "a".repeat(64),
      signed_latest: false,
      signature_id: undefined,
      signed_at_ns: undefined,
    };
    const signing = { ...copy, steps: [step({}), step({ kind: TrainingStepKind.Read, title: "Sign the cleaning rules", body: "", state: TrainingStepState.Now, doc })] };
    const signed = {
      ...signing,
      completed_at_ns: 1_797_444_000_000_000_000n,
      steps: [step({}), { ...signing.steps[1], state: TrainingStepState.Done, doc: { ...doc, signed_latest: true, signature_id: 9n, signed_at_ns: 1_797_444_000_000_000_000n } }],
    };
    const api = fakeApi(signing);
    api.sign_training_step.mockImplementation(async () => okv(signed));
    wrap(<MyTrainingScreen api={api} />);
    expect(await screen.findByText("I follow the cleaning rules.")).toBeTruthy();
    expect(screen.getByText("version 2")).toBeTruthy();
    const sign = screen.getByRole("button", { name: "Sign" }) as HTMLButtonElement;
    fireEvent.change(screen.getByLabelText("Type your full name to sign"), { target: { value: "Mai Tran" } });
    expect(sign.disabled).toBe(true);
    fireEvent.click(screen.getByLabelText("I have read this and I agree."));
    expect(sign.disabled).toBe(false);
    fireEvent.click(sign);
    await waitFor(() => expect(api.sign_training_step).toHaveBeenCalledWith(1n, 1, "Mai Tran"));
    expect(await screen.findByText("Signed. Your signed copy is kept.")).toBeTruthy();
    expect(screen.getByText(/Sign · done · signed/)).toBeTruthy();
    URL.createObjectURL = vi.fn(() => "blob:x");
    fireEvent.click(screen.getByRole("button", { name: "Open signed copy" }));
    await waitFor(() => expect(api.signed_hr_doc_pdf).toHaveBeenCalledWith(9n));
  });

  it("doesn't ask again for a version already signed", async () => {
    const doc = { doc_id: 4n, name: "Cleaning rules", version: 1, body: "Rules.", sha256: "a".repeat(64), signed_latest: true, signature_id: 3n, signed_at_ns: 1_797_444_000_000_000_000n };
    const api = fakeApi({ ...copy, steps: [step({ kind: TrainingStepKind.Read, title: "Sign", body: "", state: TrainingStepState.Now, doc })] });
    wrap(<MyTrainingScreen api={api} />);
    expect(await screen.findByText(/You already signed this version of Cleaning rules/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "I've done this step" }));
    await waitFor(() => expect(api.sign_training_step).toHaveBeenCalledWith(1n, 0, ""));
  });
});
