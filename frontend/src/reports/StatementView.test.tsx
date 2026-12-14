import { fireEvent, render, screen } from "@testing-library/react";
import { BasisKey, StatementKind, StatementSection, type StatementView } from "../bindings/organization/organization";
import { Statement, scopeFromKey, scopeKey } from "./StatementView";

const pnl: StatementView = {
  kind: StatementKind.ProfitAndLoss,
  basis: BasisKey.Accrual,
  from_period: 202601,
  to_period: 202611,
  lines: [
    { section: StatementSection.Revenue, code: "4000", name: "Service revenue", drill: [{ legal_entity_id: 2n, account_id: 30n }], amount_cents: 80000n, by_company: [] },
    { section: StatementSection.Expense, code: "6100", name: "Rent", drill: [{ legal_entity_id: 2n, account_id: 40n }], amount_cents: 20000n, by_company: [] },
  ],
  eliminations: [],
  intercompany_mismatch_cents: 0n,
  totals: [
    { name: "revenue", amount_cents: 80000n },
    { name: "expenses", amount_cents: 20000n },
    { name: "net_income", amount_cents: 60000n },
  ],
};

test("shows sections, totals and drills into a number", () => {
  const onDrill = vi.fn();
  render(<Statement st={pnl} onDrill={onDrill} />);
  expect(screen.getByText("Jan 2026 to Nov 2026")).toBeInTheDocument();
  expect(screen.getByTestId("total-net_income")).toHaveTextContent("$600.00");
  fireEvent.click(screen.getByRole("button", { name: "Lines behind Rent" }));
  expect(onDrill).toHaveBeenCalledWith([{ legal_entity_id: 2n, account_id: 40n }], "Rent");
});

test("a balance sheet that doesn't balance says so", () => {
  render(
    <Statement
      st={{
        ...pnl,
        kind: StatementKind.BalanceSheet,
        lines: [],
        totals: [
          { name: "assets", amount_cents: 100n },
          { name: "liabilities", amount_cents: 0n },
          { name: "equity", amount_cents: 50n },
        ],
      }}
    />,
  );
  expect(screen.getByText("As of the end of Nov 2026")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toBeInTheDocument();
});

test("scope keys round-trip", () => {
  for (const k of ["org", "c4", "u9"]) expect(scopeKey(scopeFromKey(k))).toBe(k);
});

test("a combined statement shows each company, the eliminations and the group (#298)", () => {
  const names: Record<string, string> = { "1": "Bloom Spa LLC", "2": "Bloom Spa Bellevue LLC" };
  render(
    <Statement
      companyName={(id) => names[String(id)]}
      st={{
        ...pnl,
        kind: StatementKind.BalanceSheet,
        lines: [
          {
            section: StatementSection.Asset,
            code: "1000",
            name: "Bank",
            drill: [],
            amount_cents: 80_000n,
            by_company: [
              { legal_entity_id: 1n, amount_cents: 60_000n },
              { legal_entity_id: 2n, amount_cents: 20_000n },
            ],
          },
          { section: StatementSection.Asset, code: "1400", name: "Due from related companies", drill: [], amount_cents: 8_350n, by_company: [{ legal_entity_id: 1n, amount_cents: 8_350n }] },
        ],
        eliminations: [{ section: StatementSection.Asset, code: "1400", name: "Due from related companies", drill: [], amount_cents: -8_000n, by_company: [] }],
        intercompany_mismatch_cents: 350n,
        totals: [{ name: "assets", amount_cents: 80_350n }],
      }}
    />,
  );
  expect(screen.getByRole("columnheader", { name: "Bloom Spa Bellevue LLC" })).toBeInTheDocument();
  expect(screen.getByRole("columnheader", { name: "Eliminations" })).toBeInTheDocument();
  const row = screen.getByText("Due from related companies").closest("tr")!;
  expect(row).toHaveTextContent("($80.00)");
  expect(row).toHaveTextContent("$3.50");
  expect(screen.getByRole("status")).toHaveTextContent("don't match by $3.50");
});
