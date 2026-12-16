import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { CatalogKey, PayTypeKey, ProgramKindKey, RoleKey, type CatalogsView, type JobTitleView } from "../bindings/organization/organization";
import { CatalogsScreen, TITLE_ROLES, parsePercent, payBand, percent, programDates, type CatalogActions } from "./CatalogsSection";

const title = (t: Partial<JobTitleView> = {}): JobTitleView => ({
  id: 1n,
  name: "Specialist",
  pay_type: PayTypeKey.Hourly,
  pay_min_cents: 2200n,
  pay_max_cents: 3200n,
  billable: true,
  bill_rate_cents: 7000n,
  cost_rate_cents: 3000n,
  default_role: RoleKey.Staff,
  archived: false,
  ...t,
});

const catalogs = (c: Partial<CatalogsView> = {}): CatalogsView => ({
  job_titles: [title(), title({ id: 2n, name: "Old title", archived: true })],
  business_lines: [{ id: 3n, name: "Classes", started_on: "2026-02-01", planned: false, target_margin_bp: 2100, growth_bp: 2500, archived: false }],
  programs: [{ id: 4n, name: "Visit rewards", kind: ProgramKindKey.Loyalty, applies_to: "Every 6th visit $20 off", archived: false }],
  ...c,
});

function show(c: CatalogsView, canEdit = true) {
  const actions: CatalogActions = {
    saveTitle: vi.fn(async () => {}),
    saveLine: vi.fn(async () => {}),
    saveProgram: vi.fn(async () => {}),
    archive: vi.fn(async () => {}),
  };
  render(<CatalogsScreen catalogs={c} canEdit={canEdit} actions={actions} />);
  return actions;
}

test("formats bands, percentages and dates plainly", () => {
  expect(payBand(title())).toBe("$22–$32 an hour");
  expect(payBand(title({ pay_type: PayTypeKey.Salary, pay_min_cents: 5_800_000n, pay_max_cents: 7_400_000n }))).toBe("$58,000–$74,000 a year");
  expect(parsePercent("25%")).toBe(2500);
  expect(parsePercent("7.5")).toBe(750);
  expect(parsePercent("")).toBeUndefined();
  expect(parsePercent("lots")).toBeNull();
  expect(percent(2500)).toBe("25%");
  expect(programDates({ starts_on: "2026-10-01" } as never)).toBe("Oct 1, 2026 – open");
  expect(programDates({} as never)).toBe("Ongoing");
  expect(TITLE_ROLES).not.toContain(RoleKey.Owner);
  expect(TITLE_ROLES).not.toContain(RoleKey.Admin);
});

test("lists each catalog and hides archived items until asked", () => {
  show(catalogs());
  const titles = screen.getByRole("region", { name: "Job titles" });
  expect(within(titles).getByText("$22–$32 an hour")).toBeInTheDocument();
  expect(within(titles).queryByText("Old title")).not.toBeInTheDocument();
  fireEvent.click(within(titles).getByRole("button", { name: "Show archived (1)" }));
  expect(within(titles).getByText("Old title")).toBeInTheDocument();
  expect(screen.getByText("Your setting: 25% a year")).toBeInTheDocument();
  expect(screen.getByText("From actuals")).toBeInTheDocument();
  expect(screen.getByText("Ongoing")).toBeInTheDocument();
});

test("adds a job title with dollar amounts in cents", async () => {
  const a = show(catalogs({ job_titles: [] }));
  fireEvent.click(screen.getByRole("button", { name: "+ New title" }));
  fireEvent.change(screen.getByLabelText("Title"), { target: { value: "Assistant" } });
  fireEvent.change(screen.getByLabelText("Pay from (per hour)"), { target: { value: "17" } });
  fireEvent.change(screen.getByLabelText("Pay to (per hour)"), { target: { value: "22.50" } });
  fireEvent.change(screen.getByLabelText("Price per hour"), { target: { value: "45" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(a.saveTitle).toHaveBeenCalledWith(
      expect.objectContaining({ id: undefined, name: "Assistant", pay_min_cents: 1700n, pay_max_cents: 2250n, bill_rate_cents: 4500n, cost_rate_cents: undefined }),
    ),
  );
});

test("a bad amount is caught before saving", async () => {
  const a = show(catalogs({ programs: [] }));
  fireEvent.click(screen.getByRole("button", { name: "+ New program" }));
  fireEvent.change(screen.getByLabelText("Program"), { target: { value: "Spring" } });
  fireEvent.change(screen.getByLabelText("Budget"), { target: { value: "ten" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Budget must be a dollar amount");
  expect(a.saveProgram).not.toHaveBeenCalled();
});

test("edits a business line, keeping blanks as 'from actuals', and archives", async () => {
  const a = show(catalogs());
  fireEvent.click(screen.getByRole("button", { name: "Edit Classes" }));
  fireEvent.change(screen.getByLabelText("Growth a year for planning (blank: from actuals)"), { target: { value: "" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.saveLine).toHaveBeenCalledWith(expect.objectContaining({ id: 3n, growth_bp: undefined, target_margin_bp: 2100 })));
  fireEvent.click(screen.getByRole("button", { name: "Archive Visit rewards" }));
  await waitFor(() => expect(a.archive).toHaveBeenCalledWith(CatalogKey.Program, 4n, true));
});

test("people who can't manage the organization only read", () => {
  show(catalogs(), false);
  expect(screen.queryByRole("button", { name: /New/ })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Edit|Archive/ })).not.toBeInTheDocument();
});
