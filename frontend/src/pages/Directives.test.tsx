import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { DirectiveKind, DirectiveStatus, type DirectiveView } from "../bindings/organization/organization";
import { DirectivesScreen, type DirectiveActions } from "./Directives";

const base: DirectiveView = {
  id: 1n,
  kind: DirectiveKind.Directive,
  sender: "lan-principal",
  sender_name: "Lan Pham",
  recipient: "huy-principal",
  recipient_name: "Huy Ngo",
  node_id: 5n,
  node_name: "Redmond",
  record: undefined,
  text: "Share next month's schedule",
  due_date: "2027-12-18",
  status: DirectiveStatus.Open,
  answer: "",
  days_late: 0,
  escalation: 0,
  escalated_name: undefined,
  created_at_ns: 0n,
  can_close: true,
  can_answer: false,
};
const recipients = [{ principal: "huy-principal", name: "Huy Ngo", role: "Location manager", node_id: 5n, node_name: "Redmond" }];
const mk = (): DirectiveActions => ({ send: vi.fn(async () => {}), answer: vi.fn(async () => {}), close: vi.fn(async () => {}) });

test("an overseer sends a directive to a manager under them", async () => {
  const a = mk();
  render(<DirectivesScreen list={[]} recipients={recipients} actions={a} today="2027-12-14" />);
  expect(screen.getByText("Nothing open.")).toBeInTheDocument();
  const send = screen.getByRole("button", { name: "Send directive" });
  expect(send).toBeDisabled();
  fireEvent.change(screen.getByLabelText("To"), { target: { value: "huy-principal|5" } });
  fireEvent.change(screen.getByLabelText("What you need"), { target: { value: "Share next month's schedule" } });
  fireEvent.change(screen.getByLabelText("Due"), { target: { value: "2027-12-18" } });
  fireEvent.click(send);
  await waitFor(() =>
    expect(a.send).toHaveBeenCalledWith({ kind: DirectiveKind.Directive, recipient: "huy-principal", node_id: 5n, record: undefined, text: "Share next month's schedule", due_date: "2027-12-18" }),
  );
});

test("a correction request needs the record to fix", () => {
  render(<DirectivesScreen list={[]} recipients={recipients} actions={mk()} today="2027-12-14" />);
  fireEvent.change(screen.getByLabelText("To"), { target: { value: "huy-principal|5" } });
  fireEvent.change(screen.getByLabelText("Kind"), { target: { value: DirectiveKind.Correction } });
  fireEvent.change(screen.getByLabelText("What you need"), { target: { value: "Attach the receipt" } });
  fireEvent.change(screen.getByLabelText("Due"), { target: { value: "2027-12-18" } });
  expect(screen.getByRole("button", { name: "Send directive" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Record to fix"), { target: { value: "expense_claim:12" } });
  expect(screen.getByRole("button", { name: "Send directive" })).toBeEnabled();
});

test("late ones show who they went to; the sender closes", async () => {
  const a = mk();
  const late = { ...base, days_late: 4, escalation: 1, escalated_name: "Minh Do" };
  render(<DirectivesScreen list={[late]} recipients={[]} actions={a} today="2027-12-22" />);
  expect(screen.getByText("Huy Ngo · Redmond")).toBeInTheDocument();
  expect(screen.getByText("4 days late · sent to Minh Do")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Send directive" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Close it" }));
  await waitFor(() => expect(a.close).toHaveBeenCalledWith(1n));
});

test("the recipient answers or marks it done", async () => {
  const a = mk();
  const mine = { ...base, can_close: false, can_answer: true };
  render(<DirectivesScreen list={[mine]} recipients={[]} actions={a} today="2027-12-14" />);
  expect(screen.getByText("From Lan Pham · Redmond")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Mark done" }));
  await waitFor(() => expect(a.answer).toHaveBeenCalledWith(1n, ""));
  fireEvent.change(screen.getByLabelText(/Answer to/), { target: { value: "Shared it" } });
  fireEvent.click(screen.getByRole("button", { name: "Send answer" }));
  await waitFor(() => expect(a.answer).toHaveBeenCalledWith(1n, "Shared it"));
});
