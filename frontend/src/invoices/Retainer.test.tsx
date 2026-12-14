import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BillingMethod, InvoiceStatus, RetainerAction, RetainerState, type ClientView, type RetainerView } from "../bindings/organization/organization";
import { draftState, monthLabel, RetainerPanel, type RetainerActions } from "./Retainer";

const client = { id: 7n, name: "Northwind Dental", billing_method: BillingMethod.Retainer, archived: false } as ClientView;
const view: RetainerView = {
  client_id: 7n,
  amount_cents: 250_000n,
  description: "Monthly bookkeeping retainer",
  day: 25,
  next_on: "2026-12-25",
  state: RetainerState.Active,
  drafts: [
    { month: "2027-01", invoice_id: 3n, total_cents: 250_000n, status: InvoiceStatus.Draft, prepared_on: "2026-12-25" },
    { month: "2026-12", invoice_id: 2n, total_cents: 250_000n, status: InvoiceStatus.Paid, prepared_on: "2026-11-25" },
  ],
};

function show(v: RetainerView | undefined, canEdit = true) {
  const actions: RetainerActions = { load: vi.fn(async () => v), save: vi.fn(async () => {}), setState: vi.fn(async () => {}) };
  render(<RetainerPanel client={client} canEdit={canEdit} actions={actions} onClose={() => {}} />);
  return actions;
}

test("labels read like the mockup", () => {
  expect(monthLabel("2027-01")).toBe("January 2027");
  expect(draftState(view.drafts[0])).toBe("Prepared 2026-12-25");
  expect(draftState(view.drafts[1])).toBe("Sent and paid");
});

test("an existing retainer shows its next date and drafts and can be paused", async () => {
  const a = show(view);
  expect(await screen.findByText(/Next draft 2026-12-25/)).toBeInTheDocument();
  expect(screen.getByText("January 2027")).toBeInTheDocument();
  expect(screen.getByLabelText("Monthly amount")).toHaveValue("2,500.00");
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  await waitFor(() => expect(a.setState).toHaveBeenCalledWith(7n, RetainerAction.Pause));
});

test("starting a retainer on the 31st", async () => {
  const a = show(undefined);
  fireEvent.change(await screen.findByLabelText("Monthly amount"), { target: { value: "2000" } });
  fireEvent.change(screen.getByLabelText("Prepare on day"), { target: { value: "31" } });
  fireEvent.click(screen.getByRole("button", { name: "Start retainer" }));
  await waitFor(() => expect(a.save).toHaveBeenCalledWith(7n, { amount_cents: 200_000n, day: 31, description: "Monthly retainer" }));
});

test("a bad day is refused before saving, and readers get no form", async () => {
  const a = show(undefined);
  fireEvent.change(await screen.findByLabelText("Monthly amount"), { target: { value: "2000" } });
  fireEvent.change(screen.getByLabelText("Prepare on day"), { target: { value: "32" } });
  fireEvent.click(screen.getByRole("button", { name: "Start retainer" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("The day is 1 to 31.");
  expect(a.save).not.toHaveBeenCalled();
});

test("readers see the retainer without changing it", async () => {
  show({ ...view, state: RetainerState.Stopped, stopped_reason: "the client is archived" }, false);
  expect(await screen.findByText(/Stopped: the client is archived/)).toBeInTheDocument();
  expect(screen.queryByLabelText("Monthly amount")).toBeNull();
});
