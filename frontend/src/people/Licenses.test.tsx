import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { NodeKindKey, PayTypeKey, RoleKey, type JobTitleView, type LicenseTypeView, type LicenseView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { LicensePhoto } from "../bindings/organization/enums";
import { countsByType, expiryChip, hasStatus, licensesCsv, LicensesScreen, MyLicensesScreen } from "./Licenses";
import { lasts, suggestExpiry, typeInput } from "./LicenseTypes";
import { translate } from "../i18n";

// The tab lives in the address; start each test on the first tab.
beforeEach(() => window.history.replaceState(null, "", "/people/licenses"));

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const t = ((k: string, v?: Record<string, unknown>) => translate("en", k as never, v as never)) as never;

const lic = (id: bigint, holder: string, days: bigint | undefined, more: Partial<LicenseView> = {}): LicenseView => ({
  id,
  type_id: 1n,
  type_name: "Nail technician (TDLR)",
  person_id: 9n,
  holder,
  place_id: 3n,
  place: "Plano",
  issuer: "TDLR",
  number_last4: "5678",
  expires_on: "2027-01-10",
  days_left: days,
  checked: true,
  added_at_ns: 1n,
  ...more,
});

const nodes: NodeView[] = [
  { id: 2n, kind: NodeKindKey.LegalEntity, name: "Lotus Petal", time_zone: "America/Chicago", archived: false },
  { id: 3n, kind: NodeKindKey.Location, name: "Plano", parent_id: 2n, legal_entity_id: 2n, time_zone: "America/Chicago", archived: false },
];
const titles: JobTitleView[] = [{ id: 7n, name: "Nail technician", pay_type: PayTypeKey.Hourly, billable: false, default_role: RoleKey.Staff, archived: false }];
const bao: PersonView = {
  id: 9n,
  can_manage: true,
  display_name: "Bao Tran",
  jobs: [{ id: 40n, location_id: 3n, company_id: 2n, title_archived: false, pay_type: PayTypeKey.Hourly, start_date: "2026-01-05", person_id: 9n, current: true }],
};

test("expiry reads as a chip, and the export keeps only the last 4", () => {
  expect(expiryChip({ days_left: -2n, expires_on: "2026-12-11" }, t)).toEqual({ text: "Expired", tone: "bad" });
  expect(expiryChip({ days_left: 5n, expires_on: "x" }, t).tone).toBe("bad");
  expect(expiryChip({ days_left: 25n, expires_on: "x" }, t)).toEqual({ text: "In 25 days", tone: "wait" });
  expect(expiryChip({ days_left: 200n, expires_on: "x" }, t).text).toBe("Valid");
  expect(expiryChip({ days_left: undefined, expires_on: undefined }, t).text).toBe("No expiry");
  const csv = licensesCsv([lic(1n, "Bao Tran", 5n)]);
  expect(csv).toContain("Bao Tran,Nail technician (TDLR),Plano,TDLR,5678,2027-01-10,5,yes");
});

const ty = (id: bigint, name: string, more: Partial<LicenseTypeView> = {}): LicenseTypeView => ({
  id,
  company_id: 2n,
  name,
  for_place: false,
  for_business: false,
  archived: false,
  title_ids: new BigUint64Array(),
  place_ids: new BigUint64Array(),
  any_of: [],
  group: "",
  issuer: "",
  short_name: "",
  expires: true,
  valid_months: 0,
  remind_days: Uint32Array.from([60, 30, 7]),
  renew_note: "",
  photo: LicensePhoto.Optional,
  ask_issued_on: false,
  review: false,
  on_file: 0,
  ...more,
});

const tdlr = ty(1n, "Nail technician (TDLR)", { title_ids: BigUint64Array.from([7n]), group: "Professional", issuer: "Texas TDLR", valid_months: 24, on_file: 2 });

function fakeApi(rows: LicenseView[], types: LicenseTypeView[] = [tdlr]) {
  return {
    licenses: vi.fn(async () => okv({ licenses: rows, missing: [{ type_id: 1n, type_name: "Nail technician (TDLR)", person_id: 10n, holder: "Kim Le", place_id: 3n, place: "Plano" }] })),
    license_types: vi.fn(async () => okv(types)),
    save_license: vi.fn(async () => okv(5n)),
    save_license_type: vi.fn(async () => okv(2n)),
    merge_license_types: vi.fn(async () => okv(1)),
    check_license: vi.fn(async () => okv(null)),
  };
}

test("the list shows soonest expiry, who lacks one, and HR checks a license", async () => {
  const api = fakeApi([lic(1n, "Bao Tran", -1n), lic(2n, "Mai Nguyen", 25n, { checked: false })]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  expect(await screen.findByText("Missing a required license (1)")).toBeInTheDocument();
  expect(screen.getByText("Kim Le: Nail technician (TDLR) · Plano")).toBeInTheDocument();
  expect(within(screen.getByRole("region", { name: "Licenses" })).getByText("Expired")).toBeInTheDocument();
  expect(screen.getAllByText(/••5678/)).toHaveLength(2);
  fireEvent.click(screen.getByRole("button", { name: "Check Mai Nguyen's license" }));
  await waitFor(() => expect(api.check_license).toHaveBeenCalledWith(2n));
});

test("HR adds a license for a person", async () => {
  const api = fakeApi([]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  fireEvent.click(screen.getByRole("button", { name: "Add license" }));
  const form = screen.getByRole("form", { name: "Add license" });
  await within(form).findByRole("option", { name: "Nail technician (TDLR)" });
  fireEvent.change(within(form).getByLabelText("License"), { target: { value: "1" } });
  fireEvent.change(within(form).getByLabelText("Person"), { target: { value: "9" } });
  fireEvent.change(within(form).getByLabelText("License number"), { target: { value: "MAN-0012345678" } });
  fireEvent.change(within(form).getByLabelText("Expires"), { target: { value: "2028-06-30" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save license" }));
  await waitFor(() => expect(api.save_license).toHaveBeenCalledWith(expect.objectContaining({ type_id: 1n, person_id: 9n, place_id: undefined, number: "MAN-0012345678", expires_on: "2028-06-30" })));
});

test("on Me, a person sees theirs and adds a renewal for HR to check", async () => {
  const api = {
    my_licenses: vi.fn(async () => okv([lic(1n, "Bao Tran", 20n, { checked: false })])),
    license_types: fakeApi([]).license_types,
    save_license: vi.fn(async () => okv(5n)),
  };
  wrap(<MyLicensesScreen api={api as never} company={2n} person={9n} />);
  expect(await screen.findByText(/waiting for HR to check/)).toBeInTheDocument();
  fireEvent.click(await screen.findByRole("button", { name: "Add a renewed license" }));
  const form = screen.getByRole("form", { name: "Add a renewed license" });
  fireEvent.change(within(form).getByLabelText("License"), { target: { value: "1" } });
  fireEvent.change(within(form).getByLabelText("Issued by"), { target: { value: "TDLR" } });
  fireEvent.change(within(form).getByLabelText("License number"), { target: { value: "9999" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save license" }));
  await waitFor(() => expect(api.save_license).toHaveBeenCalledWith(expect.objectContaining({ type_id: 1n, person_id: 9n, number: "9999" })));
});

test("statuses, counts per type, lengths and the suggested expiry", () => {
  expect(hasStatus({ days_left: -1n, checked: true }, "expired")).toBe(true);
  expect(hasStatus({ days_left: 40n, checked: true }, "soon")).toBe(true);
  expect(hasStatus({ days_left: 400n, checked: false }, "attention")).toBe(true);
  expect(hasStatus({ days_left: 400n, checked: true }, "attention")).toBe(false);
  expect(hasStatus({ days_left: undefined, checked: true }, "valid")).toBe(true);
  const counts = countsByType([lic(1n, "Bao", -1n), lic(2n, "Mai", 20n), lic(3n, "Tina", 300n)], [{ type_id: 1n, type_name: "x", holder: "Kim", place_id: 3n, place: "Plano" }], [tdlr]);
  expect(counts).toEqual([{ type_id: 1n, name: "Nail technician (TDLR)", on_file: 3, soon: 1, expired: 1, missing: 1, review: false }]);
  expect(lasts({ expires: true, valid_months: 24 }, t)).toBe("Every 2 years");
  expect(lasts({ expires: true, valid_months: 12 }, t)).toBe("Every year");
  expect(lasts({ expires: false, valid_months: 0 }, t)).toBe("Never runs out");
  expect(suggestExpiry(24, new Date(2026, 11, 17))).toBe("2028-12-17");
  expect(suggestExpiry(0)).toBeUndefined();
  expect(typeInput(tdlr, { archived: true })).toMatchObject({ id: 1n, name: "Nail technician (TDLR)", archived: true, group: "Professional", remind_days: Uint32Array.from([60, 30, 7]) });
});

test("filters narrow the list and the export, and group by type shows counts", async () => {
  const api = fakeApi([lic(1n, "Bao Tran", -1n), lic(2n, "Mai Nguyen", 400n)]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  await screen.findByText("Bao Tran · Nail technician (TDLR)");
  fireEvent.change(screen.getByLabelText("Status"), { target: { value: "expired" } });
  expect(screen.queryByText("Mai Nguyen · Nail technician (TDLR)")).not.toBeInTheDocument();
  expect(screen.getByText("Bao Tran · Nail technician (TDLR)")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Status"), { target: { value: "" } });
  fireEvent.click(screen.getByLabelText("Group by type"));
  const table = screen.getByRole("table");
  expect(within(table).getByRole("button", { name: "Nail technician (TDLR)" })).toBeInTheDocument();
});

test("HR adds a license nobody set up yet with Something else", async () => {
  const api = fakeApi([]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  fireEvent.click(screen.getByRole("button", { name: "Add license" }));
  const form = screen.getByRole("form", { name: "Add license" });
  await within(form).findByRole("option", { name: "Nail technician (TDLR)" });
  fireEvent.change(within(form).getByLabelText("License"), { target: { value: "new" } });
  fireEvent.change(within(form).getByLabelText("Name of the license"), { target: { value: "Lash extension certificate" } });
  fireEvent.change(within(form).getByLabelText("Person"), { target: { value: "9" } });
  fireEvent.change(within(form).getByLabelText("Issued by"), { target: { value: "Lash Academy" } });
  fireEvent.change(within(form).getByLabelText("License number"), { target: { value: "LA-4410" } });
  expect(within(form).getByText(/new license type for HR to review/)).toBeInTheDocument();
  fireEvent.click(within(form).getByRole("button", { name: "Save license" }));
  await waitFor(() =>
    expect(api.save_license).toHaveBeenCalledWith(expect.objectContaining({ type_id: 0n, person_id: 9n, new_type: { company_id: 2n, name: "Lash extension certificate", for_business: false } })),
  );
});

test("the types tab edits a type with its reminder days and any one of", async () => {
  const op = ty(4n, "Operator", { group: "Professional" });
  const api = fakeApi([], [tdlr, op]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  fireEvent.click(screen.getByRole("tab", { name: /License types/ }));
  expect(await screen.findByText(/required for Nail technician/)).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Professional" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Edit Nail technician (TDLR)" }));
  const form = screen.getByRole("form", { name: "Edit license type" });
  fireEvent.click(within(form).getByLabelText("90 days"));
  fireEvent.click(within(form).getByLabelText("60 days"));
  const anyOf = within(form).getByRole("group", { name: "Any one of, for Nail technician" });
  fireEvent.click(within(anyOf).getByLabelText("Operator"));
  fireEvent.change(within(form).getByLabelText("Before renewing (shown in each reminder)"), { target: { value: "4 hours of classes" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save license type" }));
  await waitFor(() => expect(api.save_license_type).toHaveBeenCalled());
  const sent = api.save_license_type.mock.calls[0] as unknown as [Record<string, unknown>];
  expect(sent[0]).toMatchObject({ id: 1n, name: "Nail technician (TDLR)", renew_note: "4 hours of classes", issuer: "Texas TDLR", valid_months: 24 });
  expect(Array.from(sent[0].remind_days as Uint32Array)).toEqual([90, 30, 7]);
  expect(sent[0].any_of).toEqual([{ title_id: 7n, type_ids: BigUint64Array.from([4n]) }]);
});

test("merge, archive and the review tab", async () => {
  const lash = ty(5n, "Lash extension certificate", { review: true, on_file: 1 });
  const api = fakeApi([], [tdlr, lash]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  fireEvent.click(await screen.findByRole("tab", { name: "New to review (1)" }));
  fireEvent.click(await screen.findByRole("button", { name: "Keep Lash extension certificate as a type" }));
  await waitFor(() => expect(api.save_license_type).toHaveBeenCalledWith(expect.objectContaining({ id: 5n, name: "Lash extension certificate", archived: false })));
  fireEvent.click(screen.getByRole("button", { name: "Fold Lash extension certificate into another type" }));
  fireEvent.click(screen.getByRole("button", { name: "Merge 1 licenses" }));
  await waitFor(() => expect(api.merge_license_types).toHaveBeenCalledWith(5n, 1n));
  fireEvent.click(screen.getByRole("tab", { name: /License types/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Archive Nail technician (TDLR)" }));
  await waitFor(() => expect(api.save_license_type).toHaveBeenCalledWith(expect.objectContaining({ id: 1n, archived: true })));
});

test("on Me, a person adds a license nobody set up yet", async () => {
  const api = { my_licenses: vi.fn(async () => okv([])), license_types: fakeApi([]).license_types, save_license: vi.fn(async () => okv(5n)) };
  wrap(<MyLicensesScreen api={api as never} company={2n} person={9n} />);
  fireEvent.click(await screen.findByRole("button", { name: "Add a renewed license" }));
  const form = screen.getByRole("form", { name: "Add a renewed license" });
  await within(form).findByRole("option", { name: "Nail technician (TDLR)" });
  fireEvent.change(within(form).getByLabelText("License"), { target: { value: "new" } });
  fireEvent.change(within(form).getByLabelText("Name of the license"), { target: { value: "CPR" } });
  fireEvent.change(within(form).getByLabelText("Issued by"), { target: { value: "Red Cross" } });
  fireEvent.change(within(form).getByLabelText("License number"), { target: { value: "77" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save license" }));
  await waitFor(() => expect(api.save_license).toHaveBeenCalledWith(expect.objectContaining({ type_id: 0n, person_id: 9n, new_type: { company_id: 2n, name: "CPR", for_business: false } })));
});
