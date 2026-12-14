import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
