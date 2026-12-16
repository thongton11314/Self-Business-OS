import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { BasisKey, EntityTypeKey, NodeKindKey, type NodeView } from "../bindings/organization/organization";
import { BusinessSetupScreen, unitKindsFor, type BusinessActions } from "./BusinessSetupPage";
import { loadVietnamese, setLanguage } from "../i18n";

const ZONES = ["America/Chicago", "America/Los_Angeles"];
const org: NodeView = { id: 1n, kind: NodeKindKey.Organization, name: "Org", time_zone: "America/Chicago", archived: false };
const company = (id: bigint, entity_type = EntityTypeKey.Company, archived = false): NodeView => ({
  id,
  parent_id: 1n,
  legal_entity_id: id,
  kind: NodeKindKey.LegalEntity,
  name: `Company ${id}`,
  time_zone: "America/Los_Angeles",
  archived,
  entity: { entity_type, currency: "USD", basis: BasisKey.Accrual, fiscal_year_start_month: 7 },
});
const location: NodeView = {
  id: 10n,
  parent_id: 2n,
  legal_entity_id: 2n,
  kind: NodeKindKey.Location,
  name: "Downtown",
  time_zone: "America/Los_Angeles",
  archived: false,
  address: "12 Pike St, Seattle, WA 98101",
};

function show(nodes: NodeView[]) {
  const actions: BusinessActions = {
    addCompany: vi.fn(async () => {}),
    addUnit: vi.fn(async () => {}),
    setAddress: vi.fn(async () => {}),
    setArchived: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
  };
  render(<BusinessSetupScreen nodes={nodes} zones={ZONES} actions={actions} />);
  return actions;
}

test("a holding office is offered only under a holding company", () => {
  expect(unitKindsFor(company(2n))).not.toContain(NodeKindKey.HoldingOffice);
  expect(unitKindsFor(company(3n, EntityTypeKey.Holding))).toContain(NodeKindKey.HoldingOffice);
});

test("with no company yet, locations wait for the first company", () => {
  show([org]);
  expect(screen.getByText(/No companies yet/)).toBeInTheDocument();
  expect(screen.getByText("Add a company first.")).toBeInTheDocument();
});

test("adds a company with its fiscal year and time zone", async () => {
  const a = show([org]);
  fireEvent.change(screen.getByLabelText("Legal name"), { target: { value: "Northwest Services LLC" } });
  fireEvent.change(screen.getByLabelText("Tax id (optional)"), { target: { value: "12-3456789" } });
  fireEvent.change(screen.getByLabelText("Fiscal year starts"), { target: { value: "4" } });
  fireEvent.click(screen.getByRole("button", { name: "Add company" }));
  await waitFor(() =>
    expect(a.addCompany).toHaveBeenCalledWith({
      name: "Northwest Services LLC",
      entity_type: EntityTypeKey.Company,
      tax_id: "12-3456789",
      fiscal_year_start_month: 4,
      basis: BasisKey.Accrual,
      time_zone: "America/Chicago",
    }),
  );
});

test("adds a location with a typed address, in the company's time zone", async () => {
  const a = show([org, company(2n)]);
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Uptown" } });
  fireEvent.change(screen.getByLabelText("Street address"), { target: { value: " 5 Main St, Portland, OR " } });
  fireEvent.click(screen.getByRole("button", { name: "Add location" }));
  await waitFor(() =>
    expect(a.addUnit).toHaveBeenCalledWith({
      legal_entity_id: 2n,
      kind: NodeKindKey.Location,
      name: "Uptown",
      time_zone: "America/Los_Angeles",
      address: "5 Main St, Portland, OR",
    }),
  );
});

test("shows locations under their company, edits an address, and archives instead of deleting", async () => {
  const a = show([org, company(2n), location, company(3n, EntityTypeKey.Company, true)]);
  expect(screen.getByText("12 Pike St, Seattle, WA 98101")).toBeInTheDocument();
  expect(screen.getByTestId("company-2")).toHaveTextContent(/fiscal year starts July/);
  expect(screen.getByTestId("company-3")).toHaveTextContent("Archived");
  fireEvent.click(screen.getByRole("button", { name: "Edit address" }));
  fireEvent.change(screen.getByLabelText("Address for Downtown"), { target: { value: "14 Pike St" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.setAddress).toHaveBeenCalledWith(10n, "14 Pike St"));
  fireEvent.click(screen.getAllByRole("button", { name: "Restore" })[0]);
  await waitFor(() => expect(a.setArchived).toHaveBeenCalledWith(3n, false));
  // An archived company can't take new locations.
  expect(screen.getByLabelText("Company")).not.toHaveTextContent("Company 3");
});

test("in Vietnamese, business setup reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show([]);
    expect(screen.getByRole("heading", { name: "Thiết lập doanh nghiệp" })).toBeInTheDocument();
    expect(screen.getByText("Chưa có công ty nào. Hãy thêm công ty đầu tiên bên dưới.")).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

test("renames the organization from its own block", async () => {
  const a = show([org, company(2n)]);
  const block = screen.getByTestId("organization");
  expect(block).toHaveTextContent("Org");
  fireEvent.click(within(block).getByRole("button", { name: "Rename" }));
  fireEvent.change(screen.getByLabelText("New name for Org"), { target: { value: "The One Nail Bar" } });
  fireEvent.click(within(block).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.rename).toHaveBeenCalledWith(1n, "The One Nail Bar"));
  await waitFor(() => expect(screen.queryByLabelText("New name for Org")).not.toBeInTheDocument());
});

test("renames a company and a location; archived rows offer no rename", async () => {
  const a = show([org, company(2n), location, company(3n, EntityTypeKey.Company, true)]);
  fireEvent.click(within(screen.getByTestId("company-2")).getAllByRole("button", { name: "Rename" })[0]);
  fireEvent.change(screen.getByLabelText("New name for Company 2"), { target: { value: "Company Two LLC" } });
  fireEvent.submit(screen.getByLabelText("New name for Company 2").closest("form")!);
  await waitFor(() => expect(a.rename).toHaveBeenCalledWith(2n, "Company Two LLC"));
  fireEvent.click(within(screen.getByTestId("unit-10")).getByRole("button", { name: "Rename" }));
  fireEvent.change(screen.getByLabelText("New name for Downtown"), { target: { value: "Pike Street" } });
  fireEvent.submit(screen.getByLabelText("New name for Downtown").closest("form")!);
  await waitFor(() => expect(a.rename).toHaveBeenCalledWith(10n, "Pike Street"));
  expect(within(screen.getByTestId("company-3")).queryByRole("button", { name: "Rename" })).not.toBeInTheDocument();
});

test("a refused rename shows the reason and keeps the form open", async () => {
  const a = show([org]);
  (a.rename as ReturnType<typeof vi.fn>).mockRejectedValueOnce(new Error("a name of 1 to 120 characters is required"));
  fireEvent.click(screen.getByRole("button", { name: "Rename" }));
  fireEvent.change(screen.getByLabelText("New name for Org"), { target: { value: "   " } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("1 to 120 characters");
  expect(screen.getByLabelText("New name for Org")).toBeInTheDocument();
});

test("saving the same name closes the form without a call", async () => {
  const a = show([org]);
  fireEvent.click(screen.getByRole("button", { name: "Rename" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(screen.queryByLabelText("New name for Org")).not.toBeInTheDocument());
  expect(a.rename).not.toHaveBeenCalled();
});

/** Places API (New) stand-in: one suggestion in Dallas. */
function fakeGoogle() {
  const fetchFields = vi.fn(async () => {});
  const place = { displayName: "Golden Crumb Bakery", formattedAddress: "408 W Davis St, Dallas, TX 75208, USA", location: { lat: () => 32.75, lng: () => -96.83 }, fetchFields };
  return {
    maps: {
      places: {
        AutocompleteSessionToken: function () {
          return {};
        },
        AutocompleteSuggestion: {
          fetchAutocompleteSuggestions: async () => ({
            suggestions: [{ placePrediction: { placeId: "gc1", mainText: "Golden Crumb Bakery", secondaryText: "W Davis St, Dallas, TX", toPlace: () => place } }],
          }),
        },
      },
    },
  };
}

test("a location found on Google fills the form, needs the owner's tick, and gets its pin", async () => {
  const actions: BusinessActions = {
    addCompany: vi.fn(async () => {}),
    addUnit: vi.fn(async () => 99n),
    pinFound: vi.fn(async () => {}),
    setAddress: vi.fn(async () => {}),
    setArchived: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
  };
  const g = fakeGoogle();
  render(<BusinessSetupScreen nodes={[org, company(2n), location]} zones={ZONES} actions={actions} google={async () => g} />);
  fireEvent.change(screen.getByRole("combobox", { name: "Add a location: search for it on Google" }), { target: { value: "golden crumb" } });
  fireEvent.click(await screen.findByRole("option", { name: /Golden Crumb Bakery/ }));
  const add = await screen.findByRole("button", { name: "Add location" });
  await waitFor(() => expect(screen.getByDisplayValue("408 W Davis St, Dallas, TX 75208")).toBeInTheDocument());
  expect(screen.getAllByDisplayValue("Golden Crumb Bakery")).toHaveLength(2);
  expect(add).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: "I own or run this business." }));
  fireEvent.click(add);
  await waitFor(() =>
    expect(actions.addUnit).toHaveBeenCalledWith({
      legal_entity_id: 2n,
      kind: NodeKindKey.Location,
      name: "Golden Crumb Bakery",
      time_zone: "America/Chicago",
      address: "408 W Davis St, Dallas, TX 75208",
    }),
  );
  await waitFor(() => expect(actions.pinFound).toHaveBeenCalledWith(99n, expect.objectContaining({ placeId: "gc1", at: { lat: 32.75, lng: -96.83 } })));
});

test("without a Google key, locations are typed by hand as before", () => {
  show([org, company(2n)]);
  expect(screen.queryByRole("combobox", { name: /search for it on Google/ })).toBeNull();
});
