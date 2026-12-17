import { render, screen, within } from "@testing-library/react";
import { AccountTypeKey, RoleKey, type AccountView } from "../bindings/organization/organization";
import { menuGroups } from "../nav/menus";
import { figuresFrom, StartHere, TOOLS } from "./AccountingStart";

const accounts = [
  { id: 1n, code: "1000", name: "Bank", account_type: AccountTypeKey.Asset, bank: true },
  { id: 2n, code: "2050", name: "Card", account_type: AccountTypeKey.Liability, bank: true },
  { id: 3n, code: "1100", name: "Accounts receivable", account_type: AccountTypeKey.Asset, bank: false },
  { id: 4n, code: "2000", name: "Accounts payable", account_type: AccountTypeKey.Liability, bank: false },
  { id: 5n, code: "4000", name: "Sales", account_type: AccountTypeKey.Revenue, bank: false },
] as AccountView[];

test("the books at a glance come from one trial balance", () => {
  const f = figuresFrom(
    [
      { account_id: 1n, debit_cents: 700_000n, credit_cents: 100_000n },
      { account_id: 2n, debit_cents: 0n, credit_cents: 30_000n },
      { account_id: 3n, debit_cents: 40_100n, credit_cents: 0n },
      { account_id: 4n, debit_cents: 10_000n, credit_cents: 68_780n },
      { account_id: 5n, debit_cents: 0n, credit_cents: 441_320n },
    ],
    accounts,
  );
  // The card is a bank account but a liability: not cash.
  expect(f).toEqual({ cashCents: 600_000n, billsCents: 58_780n, owedCents: 40_100n, balanced: false });
});

test("Start here shows four tiles, the figures and every accountant tool", () => {
  render(
    <StartHere
      company="Lotus Petal"
      canRecord
      figures={{ month: "2026-11", needYou: 6, doneThisWeek: 41, reconciled: { done: 1, of: 2 }, cashCents: 6_180_400n, billsCents: 587_800n, owedCents: 401_000n, balanced: true }}
    />,
  );
  for (const [name, href] of [
    ["Open the inbox ›", "/bank?tab=inbox"],
    ["Record money ›", "/bank?tab=record"],
    ["Reconcile ›", "/bank?tab=reconcile"],
    ["See the checklist ›", "/books?tab=periods"],
  ])
    expect(screen.getByRole("link", { name })).toHaveAttribute("href", href);
  expect(screen.getByText("6 lines need you · 41 done by itself this week")).toBeInTheDocument();
  expect(screen.getByText(/1 of 2 accounts signed off/)).toBeInTheDocument();
  expect(screen.getByText("$61,804.00")).toBeInTheDocument();
  expect(screen.getByText("Yes")).toBeInTheDocument();
  const tools = within(screen.getByRole("region", { name: "Accountant tools" }));
  expect(tools.getAllByRole("link")).toHaveLength(12);
  expect(tools.getByRole("link", { name: "Journals" })).toHaveAttribute("href", "/books?tab=journals");
  expect(tools.getByRole("link", { name: "Bank rules" })).toHaveAttribute("href", "/bank?tab=rules");
});

test("a read-only role gets no Record money tile and dashes for what it can't read", () => {
  render(<StartHere canRecord={false} figures={{ month: "2026-11" }} />);
  expect(screen.queryByRole("link", { name: "Record money ›" })).toBeNull();
  expect(screen.getAllByText("—").length).toBe(4);
});

test("old Books addresses are the tools' addresses", () => {
  expect(TOOLS.map(([, p]) => p)).toEqual(
    expect.arrayContaining(["/books?tab=accounts", "/books?tab=new-entry", "/books?tab=trial-balance", "/books?tab=opening-balances", "/books?tab=between-companies", "/bank?tab=checks"]),
  );
});

test("accountants and the finance controller open Accounting on Accountant tools; the owner on Start here", () => {
  const path = (roles: RoleKey[]) => menuGroups(roles).find((g) => g.id === "accounting")?.path;
  expect(path([RoleKey.Owner])).toBe("/accounting");
  expect(path([RoleKey.Accountant])).toBe("/accounting/tools");
  expect(path([RoleKey.FinanceController])).toBe("/accounting/tools");
  expect(path([RoleKey.Cpa])).toBe("/accounting/tools");
  expect(path([RoleKey.Owner, RoleKey.Accountant])).toBe("/accounting");
});
