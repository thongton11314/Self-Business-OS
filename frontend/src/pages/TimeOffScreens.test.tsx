import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TimeOffRequestKind, TimeOffRequestStatus, type TimeOffRequestView } from "../bindings/organization/organization";
import { DecideTimeOff, hoursText, MyTimeOff } from "./TimeOffScreens";

const req = (over: Partial<TimeOffRequestView> = {}): TimeOffRequestView => ({
  id: 1n,
  person_id: 2n,
  person_name: "Ann",
  place_id: 3n,
  first_day: "2026-12-31",
  last_day: "2027-01-02",
  kind: TimeOffRequestKind.Vacation,
  minutes_per_day: 480,
  weekdays: 3,
  note: "Family trip",
  status: TimeOffRequestStatus.Waiting,
  requested_at_ns: 0n,
  decided_by_name: undefined,
  decided_at_ns: undefined,
  reason: undefined,
  ...over,
});

test("hours read plainly", () => {
  expect(hoursText(480)).toBe("8 h");
  expect(hoursText(450)).toBe("7.5 h");
});

test("the person sees their requests, cancels a waiting one, and sees why one was sent back", async () => {
  const onCancel = vi.fn(async () => undefined);
  render(<MyTimeOff requests={[req(), req({ id: 2n, status: TimeOffRequestStatus.SentBack, decided_by_name: "Mai", reason: "We're short that week" })]} onAsk={vi.fn()} onCancel={onCancel} />);
  expect(screen.getByText("Waiting")).toBeInTheDocument();
  expect(screen.getByText("Mai: We're short that week")).toBeInTheDocument();
  expect(screen.getAllByText("Vacation · 3 weekdays × 8 h")).toHaveLength(2);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(onCancel).toHaveBeenCalledWith(1n));
});

test("asking sends the days, type and hours per day", async () => {
  const onAsk = vi.fn(async () => undefined);
  render(<MyTimeOff requests={[]} onAsk={onAsk} onCancel={vi.fn()} />);
  expect(screen.getByText("No time off asked for yet.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Ask for time off" }));
  fireEvent.change(screen.getByLabelText("First day"), { target: { value: "2026-12-31" } });
  fireEvent.change(screen.getByLabelText("Last day"), { target: { value: "2027-01-02" } });
  fireEvent.click(screen.getByLabelText("Sick"));
  fireEvent.change(screen.getByLabelText("Hours per day"), { target: { value: "7.5" } });
  fireEvent.click(screen.getByRole("button", { name: "Send to my manager" }));
  await waitFor(() => expect(onAsk).toHaveBeenCalledWith({ first_day: "2026-12-31", last_day: "2027-01-02", kind: TimeOffRequestKind.Sick, minutes_per_day: 450, note: "" }));
});

test("a refusal from the canister shows on the form", async () => {
  render(<MyTimeOff requests={[]} onAsk={vi.fn(async () => Promise.reject(new Error("You already asked for some of these days.")))} onCancel={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Ask for time off" }));
  fireEvent.change(screen.getByLabelText("First day"), { target: { value: "2026-12-31" } });
  fireEvent.click(screen.getByRole("button", { name: "Send to my manager" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("You already asked");
});

test("an approver approves, and must say why to send back", async () => {
  const onDecide = vi.fn(async () => undefined);
  render(<DecideTimeOff requests={[req()]} onDecide={onDecide} />);
  expect(screen.getByText("“Family trip”")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  expect(screen.getByRole("alert")).toHaveTextContent("Say why");
  expect(onDecide).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  await waitFor(() => expect(onDecide).toHaveBeenCalledWith(1n, true, ""));
});
