import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ReviewCheckKind, ReviewFrequency, type ReviewView } from "../bindings/organization/organization";
import { ReviewCard, ReviewList, TemplateEditor, type ReviewActions } from "./Reviews";

const review = (over: Partial<ReviewView> = {}): ReviewView => ({
  id: 3n,
  unit_id: 5n,
  unit_name: "Redmond",
  period: "2027-12",
  starts_on: "2027-12-01",
  due_date: "2027-12-31",
  signed: false,
  signed_by: undefined,
  signed_at_ns: undefined,
  notes: "",
  can_review: true,
  items: [
    { position: 1, kind: ReviewCheckKind.Drawers, label: "Cash drawers balanced every day", done: true, detail: "23 of 23 closes within $5.00." },
    { position: 2, kind: ReviewCheckKind.Receipts, label: "Every expense has a receipt", done: false, detail: "1 missing, the first $412.00 Costco on 2027-12-02." },
    { position: 3, kind: ReviewCheckKind.Manual, label: "Safety walk-through done", done: false, detail: "" },
  ],
  ...over,
});
const mk = (): ReviewActions => ({ tick: vi.fn(async () => {}), notes: vi.fn(async () => {}), signOff: vi.fn(async () => {}) });

test("system checks show their results and only reviewer items need a tick", async () => {
  const a = mk();
  render(<ReviewCard review={review()} actions={a} onCorrection={() => {}} />);
  expect(screen.getByText("System check: 1 missing, the first $412.00 Costco on 2027-12-02.")).toBeInTheDocument();
  expect(screen.getByLabelText("Every expense has a receipt")).toBeDisabled();
  expect(screen.getByRole("button", { name: "Sign off the review" })).toBeDisabled();
  expect(screen.getByText("1 reviewer items left")).toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("Safety walk-through done"));
  await waitFor(() => expect(a.tick).toHaveBeenCalledWith(3n, 3, true, ""));
});

test("a reviewer signs off once their items are ticked, or asks for a correction", async () => {
  const a = mk();
  const correction = vi.fn();
  const r = review();
  r.items[2] = { ...r.items[2], done: true };
  render(<ReviewCard review={r} actions={a} onCorrection={correction} />);
  fireEvent.click(screen.getByRole("button", { name: "Sign off the review" }));
  await waitFor(() => expect(a.signOff).toHaveBeenCalledWith(3n));
  fireEvent.click(screen.getByRole("button", { name: "Send a correction request" }));
  expect(correction).toHaveBeenCalled();
});

test("a signed review is locked", () => {
  render(<ReviewCard review={review({ signed: true, can_review: false, signed_at_ns: 1_828_000_000_000_000_000n })} actions={mk()} onCorrection={() => {}} />);
  expect(screen.queryByRole("button", { name: "Sign off the review" })).toBeNull();
  expect(screen.getByLabelText("Safety walk-through done")).toBeDisabled();
  expect(screen.getByLabelText("Reviewer notes")).toBeDisabled();
});

test("the period list shows progress and sign-offs", () => {
  const pick = vi.fn();
  render(
    <ReviewList
      list={[
        { id: 1n, unit_id: 4n, unit_name: "Bellevue", period: "2027-12", due_date: "2027-12-31", signed: false, signed_at_ns: undefined, done: 4, total: 6 },
        { id: 2n, unit_id: 6n, unit_name: "Westside", period: "2027-12", due_date: "2027-12-31", signed: false, signed_at_ns: undefined, done: 0, total: 6 },
      ]}
      onPick={pick}
    />,
  );
  expect(screen.getByText("4 of 6 done")).toBeInTheDocument();
  expect(screen.getByText("Not started")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /Westside/ }));
  expect(pick).toHaveBeenCalledWith(2n);
});

test("the owner edits the checklist and how often", async () => {
  const save = vi.fn(async () => {});
  render(<TemplateEditor template={{ frequency: ReviewFrequency.Monthly, checks: [{ kind: ReviewCheckKind.Manual, label: "Safety walk-through done" }] }} onSave={save} />);
  fireEvent.change(screen.getByLabelText("How often"), { target: { value: ReviewFrequency.Quarterly } });
  fireEvent.change(screen.getByLabelText("A new reviewer item"), { target: { value: "Fire extinguishers checked" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  fireEvent.click(screen.getByRole("button", { name: "Add Bank reconciled for last month" }));
  fireEvent.click(screen.getByRole("button", { name: "Save the checklist" }));
  await waitFor(() =>
    expect(save).toHaveBeenCalledWith({
      frequency: ReviewFrequency.Quarterly,
      checks: [
        { kind: ReviewCheckKind.Manual, label: "Safety walk-through done" },
        { kind: ReviewCheckKind.Manual, label: "Fire extinguishers checked" },
        { kind: ReviewCheckKind.Bank, label: "Bank reconciled for last month" },
      ],
    }),
  );
});
