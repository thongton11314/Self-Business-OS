import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ConsentKindKey, ConsentSourceKey, NodeKindKey, type CustomerSummaryView, type NodeView } from "../bindings/organization/organization";
import { CustomersScreen, type CustomerActions } from "./CustomersSection";

const anna: CustomerSummaryView = {
  id: 1n,
  first_name: "Anna",
  last_initial: "N",
  home_unit_id: 20n,
  visits: 2,
  first_visit: "2026-05-01",
  last_visit: "2026-05-08",
  has_phone: true,
  has_email: true,
  consent_marketing: false,
  consent_reminders: true,
  erased: false,
};
const units = [{ id: 20n, name: "Location 1", kind: NodeKindKey.Location, legal_entity_id: 10n, time_zone: "America/Chicago", archived: false } as NodeView];

function show(customers = [anna]) {
  const actions: CustomerActions = {
    open: vi.fn(async () => ({ summary: anna, visits: [{ unit_id: 20n, day: "2026-05-08", total_cents: 5_000n }] })),
    contact: vi.fn(async () => ({ id: 1n, first_name: "Anna", last_name: "Nguyen", phone: "13125550101", email: "anna@example.com" })),
    find: vi.fn(async () => [anna]),
    save: vi.fn(async () => 2n),
    exportData: vi.fn(),
    erase: vi.fn(async () => {}),
    consentHistory: vi.fn(async () => [
      { kind: ConsentKindKey.Marketing, given: false, source: ConsentSourceKey.Unsubscribe, at_ns: 1_780_000_000_000_000_000n, recorded_by: "unsubscribe-link" },
      { kind: ConsentKindKey.Reminders, given: true, source: ConsentSourceKey.Staff, at_ns: 1_770_000_000_000_000_000n, recorded_by: "manager" },
    ]),
    setConsent: vi.fn(async () => {}),
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CustomersScreen customers={customers} units={units} name="" onName={() => {}} actions={actions} />
    </QueryClientProvider>,
  );
  return actions;
}

test("the list shows first name, last initial and visits only", () => {
  show();
  expect(screen.getByRole("button", { name: "Anna N." })).toBeInTheDocument();
  expect(screen.queryByText(/Nguyen/)).toBeNull();
  expect(screen.queryByText(/555/)).toBeNull();
});

test("contact details show only after asking, which is logged by the canister", async () => {
  const a = show();
  fireEvent.click(screen.getByRole("button", { name: "Anna N." }));
  const reveal = await screen.findByRole("button", { name: "Show contact details (logged)" });
  expect(screen.queryByText("anna@example.com")).toBeNull();
  fireEvent.click(reveal);
  expect(await screen.findByText("anna@example.com")).toBeInTheDocument();
  expect(a.contact).toHaveBeenCalledWith(1n);
  expect(screen.getByRole("list", { name: "Visits" })).toHaveTextContent("2026-05-08 · Location 1");
});

test("delete on request asks first", async () => {
  const a = show();
  fireEvent.click(screen.getByRole("button", { name: "Anna N." }));
  fireEvent.click(await screen.findByRole("button", { name: "Delete on request" }));
  expect(a.erase).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Yes, delete" }));
  await waitFor(() => expect(a.erase).toHaveBeenCalledWith(1n));
});

test("managers look up by phone and add a customer", async () => {
  const a = show([]);
  expect(screen.getByText(/No customers yet/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Phone or email"), { target: { value: "(312) 555-0101" } });
  fireEvent.click(screen.getByRole("button", { name: "Look up" }));
  await waitFor(() => expect(a.find).toHaveBeenCalledWith("(312) 555-0101"));
  expect(await screen.findByRole("button", { name: "Anna N." })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add a customer" }));
  fireEvent.change(screen.getByLabelText("First name", { selector: "form input" }), { target: { value: "Linh" } });
  fireEvent.click(screen.getByRole("button", { name: "Save customer" }));
  await waitFor(() => expect(a.save).toHaveBeenCalledWith(expect.objectContaining({ first_name: "Linh", home_unit_id: 20n, phone: undefined })));
});

test("consent can be changed on the card and its dated history shown", async () => {
  const a = show();
  fireEvent.click(screen.getByRole("button", { name: "Anna N." }));
  fireEvent.click(await screen.findByRole("button", { name: "Stop reminders" }));
  await waitFor(() => expect(a.setConsent).toHaveBeenCalledWith(1n, ConsentKindKey.Reminders, false));
  fireEvent.click(screen.getByRole("button", { name: "Allow marketing" }));
  await waitFor(() => expect(a.setConsent).toHaveBeenCalledWith(1n, ConsentKindKey.Marketing, true));
  fireEvent.click(screen.getByRole("button", { name: "Consent history" }));
  const list = await screen.findByRole("list", { name: "Consent history" });
  expect(list).toHaveTextContent("Marketing withdrawn · unsubscribe link");
  expect(list).toHaveTextContent("Reminders given · recorded by staff");
});
