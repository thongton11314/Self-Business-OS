import { fireEvent, render, screen } from "@testing-library/react";
import type { PayStubView } from "../bindings/organization/organization";
import { PayStubList, printStub, stubLines } from "./PayStubs";
import { loadVietnamese, setLanguage } from "../i18n";

const stub = (over: Partial<PayStubView> = {}): PayStubView => ({
  import_id: 1n,
  company_id: 2n,
  company_name: "Nail Spa",
  period_start: "2026-11-01",
  period_end: "2026-11-15",
  pay_date: "2026-11-20",
  gross_cents: 100_000n,
  cash_tips_cents: 0n,
  paycheck_tips_cents: 0n,
  reimbursement_cents: 0n,
  employee_taxes_cents: 15_000n,
  deductions_cents: 0n,
  net_cents: 85_000n,
  deposit_cents: 60_000n,
  cash_pay_cents: 25_000n,
  corrected: false,
  ...over,
});

test("a stub lists gross, taxes, net and how it was paid, leaving out empty lines", () => {
  const lines = stubLines(stub()).map(([k]) => k);
  expect(lines).toEqual(["Gross pay", "Taxes withheld", "Net pay", "By direct deposit", "In cash"]);
  expect(stubLines(stub({ cash_pay_cents: 0n, deposit_cents: 85_000n })).map(([k]) => k)).not.toContain("In cash");
});

test("the list shows each stub, marks corrections, and prints one", () => {
  const doc = { write: vi.fn(), close: vi.fn() };
  const win = { document: doc, focus: vi.fn(), print: vi.fn() };
  const open = vi.spyOn(window, "open").mockReturnValue(win as unknown as Window);
  render(<PayStubList stubs={[stub({ corrected: true })]} name="Ann <b>" empty="none" />);
  expect(screen.getByText("Corrected")).toBeInTheDocument();
  expect(screen.getByText("$850.00")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Print or save as PDF" }));
  expect(open).toHaveBeenCalled();
  const html = doc.write.mock.calls[0][0] as string;
  expect(html).toContain("Nail Spa");
  expect(html).toContain("Ann &#60;b&#62;");
  expect(html).not.toContain("<b>");
  expect(win.print).toHaveBeenCalled();
  open.mockRestore();
});

test("no stubs shows the empty message", () => {
  render(<PayStubList stubs={[]} name="Ann" empty="No pay stubs yet." />);
  expect(screen.getByText("No pay stubs yet.")).toBeInTheDocument();
});

test("printing does nothing when the browser blocks the window", () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  expect(() => printStub(stub(), "Ann")).not.toThrow();
  open.mockRestore();
});

test("in Vietnamese, a stub's lines read in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    render(<PayStubList stubs={[stub()]} name="Ann" empty="none" />);
    expect(screen.getAllByText("Lương gộp").length).toBeGreaterThan(0);
  } finally {
    setLanguage("en");
  }
});
