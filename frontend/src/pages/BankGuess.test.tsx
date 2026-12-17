import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  AccountTypeKey,
  BankAccountKind,
  BankLineSource,
  BankLineStatus,
  NodeKindKey,
  type AccountView,
  type BankAccountView,
  type BankDoneView,
  type BankGuessView,
  type BankLineView,
  type NodeView,
} from "../bindings/organization/organization";
import { BankScreen, type BankActions, type LineFilter } from "./BankPage";
import type { MatchActions } from "./BankMatch";

const account: BankAccountView = {
  id: 1n,
  legal_entity_id: 10n,
  name: "Operating checking",
  institution: "Sample Bank",
  last4: "1234",
  kind: BankAccountKind.Checking,
  ledger_account_id: 100n,
  archived: false,
  units: [{ effective_on: "2026-01-01", unit_id: 20n }],
  new_lines: 3n,
} as BankAccountView;
const ledger = [{ id: 101n, code: "6100", name: "Supplies", account_type: AccountTypeKey.Expense, archived: false } as AccountView];
const units = [{ id: 20n, name: "Plano", kind: NodeKindKey.Location, legal_entity_id: 10n, archived: false } as NodeView];
const line = (id: bigint, cents: bigint, description: string): BankLineView => ({
  id,
  bank_account_id: 1n,
  posted_on: "2026-12-15",
  amount_cents: cents,
  description,
  source: BankLineSource.File,
  status: BankLineStatus.New,
});
const lines = [line(1n, -112626n, "GLOSSWORKS ACH"), line(2n, -8641n, "AMAZON MKTPLACE PMTS"), line(3n, 24000n, "VENMO CASHOUT 5521")];
const guesses: BankGuessView[] = [
  { line_id: 1n, reason: { __kind__: "Bill", Bill: null }, label: "Bill from Glossworks", date: "2026-12-14", sure: true, target: { __kind__: "Bill", Bill: 77n } },
  { line_id: 2n, reason: { __kind__: "History", History: { lines: 2 } }, label: "6100 Supplies at Plano", sure: false, account_id: 101n, unit_id: 20n },
  { line_id: 3n, reason: { __kind__: "Nothing", Nothing: null }, label: "", sure: false },
] as BankGuessView[];
const done: BankDoneView = {
  this_week: 1,
  lines: [{ line: { ...line(9n, -12000n, "COMCAST CABLE"), status: BankLineStatus.Categorized }, label: "6200 Utilities", rule_id: 4n, rule: "comcast", at_ns: 1n }],
};

function show(filter: LineFilter = "review") {
  const match = {
    match: vi.fn(async () => {}),
    categorize: vi.fn(async () => 1n),
    exclude: vi.fn(async () => {}),
    undo: vi.fn(async () => {}),
    saveRule: vi.fn(async () => 1n),
  } satisfies MatchActions;
  const confirmSure = vi.fn(async (ids: bigint[]) => ({ matched: BigUint64Array.from(ids), left: [] }));
  const onFilter = vi.fn();
  render(
    <BankScreen
      company={10n}
      accounts={[account]}
      ledgerAccounts={ledger}
      units={units}
      lines={lines}
      canOperate
      actions={{} as BankActions}
      openLine={vi.fn(async () => ({ line: lines[2], matches: [], close: [], suggestions: [], open: [] }))}
      matchActions={match}
      inbox={{ filter, onFilter, hasMore: false, onMore: () => {}, help: { guesses, done, confirmSure } }}
    />,
  );
  return { match, confirmSure, onFilter };
}

test("each line says what it probably is and why", () => {
  show();
  expect(screen.getByText("Bill from Glossworks")).toBeInTheDocument();
  expect(screen.getByText(/The only open bill for this amount/)).toBeInTheDocument();
  expect(screen.getByText("6100 Supplies at Plano")).toBeInTheDocument();
  expect(screen.getByText("You filed the last 2 lines like this here.")).toBeInTheDocument();
  expect(screen.getByText("Not sure yet")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Choose… VENMO CASHOUT 5521" })).toBeInTheDocument();
});

test("Confirm matches the one candidate, or files it where the last lines went", async () => {
  const { match } = show();
  fireEvent.click(screen.getByRole("button", { name: "Confirm: GLOSSWORKS ACH" }));
  await waitFor(() => expect(match.match).toHaveBeenCalledWith(1n, [{ target: { __kind__: "Bill", Bill: 77n }, amount_cents: 112626n }]));
  fireEvent.click(screen.getByRole("button", { name: "Confirm: AMAZON MKTPLACE PMTS" }));
  await waitFor(() => expect(match.categorize).toHaveBeenCalledWith(2n, 101n, 20n, ""));
});

test("Confirm sure matches sends only the lines with one exact candidate", async () => {
  const { confirmSure } = show();
  fireEvent.click(screen.getByRole("button", { name: "Confirm 1 sure matches" }));
  await waitFor(() => expect(confirmSure).toHaveBeenCalledWith([1n]));
  expect(await screen.findByText("1 confirmed. 0 left to review.")).toBeInTheDocument();
});

test("the week's count opens Done by itself, which lists what rules filed with Undo", async () => {
  const first = show();
  fireEvent.click(screen.getByRole("button", { name: "1 done by itself this week" }));
  expect(first.onFilter).toHaveBeenCalledWith("auto");
  document.body.innerHTML = "";
  const { match } = show("auto");
  expect(screen.getByText("COMCAST CABLE")).toBeInTheDocument();
  expect(screen.getByText(/Rule: comcast/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Undo: COMCAST CABLE" }));
  await waitFor(() => expect(match.undo).toHaveBeenCalledWith(9n));
});
