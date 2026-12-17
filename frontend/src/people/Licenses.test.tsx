import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { NodeKindKey, PayTypeKey, RoleKey, type JobTitleView, type LicenseView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { expiryChip, licensesCsv, LicensesScreen, MyLicensesScreen } from "./Licenses";
import { translate } from "../i18n";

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

function fakeApi(rows: LicenseView[]) {
  return {
    licenses: vi.fn(async () => okv({ licenses: rows, missing: [{ type_id: 1n, type_name: "Nail technician (TDLR)", person_id: 10n, holder: "Kim Le", place_id: 3n, place: "Plano" }] })),
    license_types: vi.fn(async () =>
      okv([{ id: 1n, company_id: 2n, name: "Nail technician (TDLR)", for_place: false, archived: false, title_ids: BigUint64Array.from([7n]), place_ids: new BigUint64Array() }]),
    ),
    save_license: vi.fn(async () => okv(5n)),
    save_license_type: vi.fn(async () => okv(2n)),
    check_license: vi.fn(async () => okv(null)),
  };
}

test("the list shows soonest expiry, who lacks one, and HR checks a license", async () => {
  const api = fakeApi([lic(1n, "Bao Tran", -1n), lic(2n, "Mai Nguyen", 25n, { checked: false })]);
  wrap(<LicensesScreen api={api as never} nodes={nodes} people={[bao]} titles={titles} />);
  expect(await screen.findByText("Missing a required license (1)")).toBeInTheDocument();
  expect(screen.getByText("Kim Le: Nail technician (TDLR) · Plano")).toBeInTheDocument();
  expect(screen.getByText("Expired")).toBeInTheDocument();
  expect(screen.getAllByText(/••5678/)).toHaveLength(2);
  expect(await screen.findByText(/required for Nail technician/)).toBeInTheDocument();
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
  fireEvent.change(within(form).getByLabelText("Issued by"), { target: { value: "TDLR" } });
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
