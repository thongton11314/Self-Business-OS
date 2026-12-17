import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  AccountTypeKey,
  BankAccountKind,
  BankLineSource,
  BankLineStatus,
  BankRuleDirection,
  NodeKindKey,
  type AccountView,
  type BankAccountView,
  type BankLineDetailView,
  type NodeView,
} from "../bindings/organization/organization";
import { centsOf, LinePanel, Rules, SuggestedRules, type MatchActions } from "./BankMatch";

const line = { id: 7n, bank_account_id: 1n, posted_on: "2026-12-05", amount_cents: -30_000n, description: "Check 1001", source: BankLineSource.File, status: BankLineStatus.New };
const bill = (id: bigint, label: string, open: bigint) => ({ target: { __kind__: "Bill" as const, Bill: id }, label, date: "2026-12-31", open_cents: open });
const categories = [{ id: 50n, code: "6100", name: "Internet", account_type: AccountTypeKey.Expense, archived: false } as AccountView];
const units = [{ id: 20n, name: "Location 1", kind: NodeKindKey.Location, legal_entity_id: 10n, time_zone: "America/Chicago", archived: false } as NodeView];

function actions(): MatchActions {
  return { match: vi.fn(async () => {}), categorize: vi.fn(async () => {}), exclude: vi.fn(async () => {}), undo: vi.fn(async () => {}), saveRule: vi.fn(async () => {}) };
}

function panel(detail: BankLineDetailView, canOperate = true) {
  const a = actions();
  const close = vi.fn();
  render(<LinePanel detail={detail} canOperate={canOperate} categories={categories} units={units} actions={a} close={close} />);
  return { a, close };
}

test("dollars become cents", () => {
  expect(centsOf("12.3")).toBe(1230n);
  expect(centsOf("$100")).toBe(10000n);
  expect(centsOf("0")).toBeUndefined();
  expect(centsOf("1.234")).toBeUndefined();
});

test("a suggestion matches in one click", async () => {
  const { a, close } = panel({ line: { ...line, amount_cents: -40_000n }, matches: [], close: [], suggestions: [bill(3n, "Bill from Vendor A-1", 40_000n)], open: [] });
  fireEvent.click(screen.getByRole("button", { name: "Match" }));
  await waitFor(() => expect(a.match).toHaveBeenCalledWith(7n, [{ target: { __kind__: "Bill", Bill: 3n }, amount_cents: 40_000n }]));
  await waitFor(() => expect(close).toHaveBeenCalled());
});

test("a split must add up to the line before it matches", async () => {
  const { a } = panel({ line, matches: [], close: [], suggestions: [], open: [bill(1n, "Bill from A", 10_000n), bill(2n, "Bill from B", 25_000n)] });
  fireEvent.click(screen.getByText(/Split across bills/));
  const go = screen.getByRole("button", { name: "Match the split" });
  fireEvent.change(screen.getByLabelText("Amount for Bill from A"), { target: { value: "100" } });
  expect(go).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Amount for Bill from B"), { target: { value: "200.00" } });
  expect(go).toBeEnabled();
  fireEvent.click(go);
  await waitFor(() =>
    expect(a.match).toHaveBeenCalledWith(7n, [
      { target: { __kind__: "Bill", Bill: 1n }, amount_cents: 10_000n },
      { target: { __kind__: "Bill", Bill: 2n }, amount_cents: 20_000n },
    ]),
  );
});

test("a line is filed to an account or excluded; a matched one shows its rule and can be undone", async () => {
  const { a } = panel({ line, matches: [], close: [], suggestions: [], open: [] });
  fireEvent.change(screen.getByLabelText("Account"), { target: { value: "50" } });
  fireEvent.change(screen.getByLabelText("Location"), { target: { value: "20" } });
  fireEvent.click(screen.getByRole("button", { name: "File it" }));
  await waitFor(() => expect(a.categorize).toHaveBeenCalledWith(7n, 50n, 20n, ""));
  fireEvent.click(screen.getByRole("button", { name: "Exclude from the books" }));
  await waitFor(() => expect(a.exclude).toHaveBeenCalledWith(7n));
});

test("a filed line shows its rule and readers get no controls", () => {
  panel(
    {
      line: { ...line, status: BankLineStatus.Categorized },
      matches: [{ kind: "category", ref_id: 50n, amount_cents: 30_000n, rule_id: 4n, label: "6100 Internet" }],
      close: [],
      suggestions: [],
      open: [],
    },
    false,
  );
  expect(screen.getByText("By rule")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
});

test("rules list and a new rule", async () => {
  const a = actions();
  const accounts = [{ id: 1n, name: "Operating", archived: false, kind: BankAccountKind.Checking } as BankAccountView];
  render(
    <Rules
      company={10n}
      rules={[{ id: 4n, legal_entity_id: 10n, contains: "comcast", direction: BankRuleDirection.Out, account_id: 50n, archived: false, lines_matched: 3n, approved: true }]}
      accounts={accounts}
      categories={categories}
      units={units}
      canOperate
      actions={a}
    />,
  );
  expect(screen.getByText(/"comcast" · Money out → 6100 Internet at the bank account's location · 3 lines/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Description contains"), { target: { value: "Square fee" } });
  fireEvent.change(screen.getByLabelText("Rule account"), { target: { value: "50" } });
  fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
  await waitFor(() => expect(a.saveRule).toHaveBeenCalledWith(expect.objectContaining({ contains: "Square fee", account_id: 50n, legal_entity_id: 10n, direction: BankRuleDirection.Out })));
  fireEvent.click(screen.getByRole("button", { name: "Turn off" }));
  await waitFor(() => expect(a.saveRule).toHaveBeenCalledWith(expect.objectContaining({ id: 4n, archived: true })));
});

test("a rule waiting for a second person can be approved", async () => {
  const a = { ...actions(), approveRule: vi.fn(async () => {}) };
  render(
    <Rules
      company={10n}
      rules={[{ id: 4n, legal_entity_id: 10n, contains: "comcast", direction: BankRuleDirection.Out, account_id: 50n, archived: false, lines_matched: 0n, approved: false }]}
      accounts={[]}
      categories={categories}
      units={units}
      canOperate
      actions={a}
    />,
  );
  expect(screen.getByText(/once someone else approves it/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  await waitFor(() => expect(a.approveRule).toHaveBeenCalledWith(4n));
});

test("a transfer to another company's account matches in one click (#296)", async () => {
  const a = actions();
  const other = { ...line, id: 9n, bank_account_id: 4n, posted_on: "2026-12-06", amount_cents: 30_000n, description: "TRANSFER FROM CHK" };
  a.transferCandidates = vi.fn(async () => [{ line: other, bank_account_name: "BECU operating", legal_entity_id: 2n, company_name: "Bloom Spa Bellevue LLC", in_transit: false }]);
  a.matchTransfer = vi.fn(async () => {});
  a.fileInTransit = vi.fn(async () => {});
  const close = vi.fn();
  render(<LinePanel detail={{ line, matches: [], close: [], suggestions: [], open: [] }} canOperate categories={categories} units={units} actions={a} close={close} />);
  expect(await screen.findByText(/Bloom Spa Bellevue LLC/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Match as transfer" }));
  await waitFor(() => expect(a.matchTransfer).toHaveBeenCalledWith(7n, 9n));
  await waitFor(() => expect(close).toHaveBeenCalled());
});

test("with no other side, the line can wait in transit", async () => {
  const a = actions();
  a.transferCandidates = vi.fn(async () => []);
  a.fileInTransit = vi.fn(async () => {});
  render(<LinePanel detail={{ line, matches: [], close: [], suggestions: [], open: [] }} canOperate categories={categories} units={units} actions={a} close={vi.fn()} />);
  expect(await screen.findByText(/opposite amount within 5 days/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "File as transfer in transit" }));
  await waitFor(() => expect(a.fileInTransit).toHaveBeenCalledWith(7n));
});

test("suggested rules can be created or dismissed", async () => {
  const s = { legal_entity_id: 1n, contains: "comcast cable", direction: BankRuleDirection.Out, account_id: 30n, unit_id: 5n, lines: 3, last_on: "2026-12-03" };
  const accept = vi.fn(async () => 9n);
  const dismiss = vi.fn(async () => {});
  render(<SuggestedRules suggestions={[s]} accountName={() => "6300 Internet"} unitName={() => "Location B"} accept={accept} dismiss={dismiss} />);
  expect(screen.getByText(/Description contains "comcast cable"/)).toHaveTextContent("6300 Internet at Location B");
  fireEvent.click(screen.getByRole("button", { name: "Create rule" }));
  await waitFor(() => expect(accept).toHaveBeenCalledWith(s));
  fireEvent.click(screen.getByRole("button", { name: "Don't suggest again" }));
  await waitFor(() => expect(dismiss).toHaveBeenCalledWith(s));
});

test("no suggestions shows a quiet line", () => {
  render(<SuggestedRules suggestions={[]} accountName={() => ""} unitName={() => ""} accept={vi.fn()} dismiss={vi.fn()} />);
  expect(screen.getByText("No suggestions right now.")).toBeInTheDocument();
});

test("a close match books the fee in the same step and can remember it", async () => {
  const a = { ...actions(), matchWith: vi.fn(async () => {}) };
  const deposit = { ...line, amount_cents: 194_655n, description: "STRIPE TRANSFER ST-88213" };
  const parts = [{ target: { __kind__: "Invoice" as const, Invoice: 42n }, amount_cents: 200_500n }];
  const cats = [
    { ...categories[0], legal_entity_id: 10n },
    { id: 52n, code: "5200", name: "Card processing fees", account_type: AccountTypeKey.Expense, archived: false, legal_entity_id: 10n } as AccountView,
  ];
  render(
    <LinePanel
      detail={{
        line: deposit,
        matches: [],
        suggestions: [],
        open: [],
        close: [{ label: "Invoice 1042 to Bluebonnet", date: "2026-12-01", parts, difference_cents: 5_845n, account_id: 52n, processor: "Stripe" }],
      }}
      canOperate
      categories={cats}
      units={units}
      actions={a}
      close={vi.fn()}
    />,
  );
  expect(screen.getByText("$58.45 short: Stripe's usual fee. It is booked with the match.")).toBeInTheDocument();
  expect((screen.getByLabelText("Book the difference to") as HTMLSelectElement).value).toBe("52");
  fireEvent.click(screen.getByLabelText("Do this next time"));
  fireEvent.click(screen.getByRole("button", { name: "Match with fee" }));
  await waitFor(() => expect(a.matchWith).toHaveBeenCalledWith(7n, parts, { account_id: 52n, unit_id: undefined, cents: 5_845n }));
  await waitFor(() => expect(a.saveRule).toHaveBeenCalledWith(expect.objectContaining({ contains: "stripe transfer", account_id: 52n, for_difference: true, legal_entity_id: 10n })));
});

test("card days that add up match without a difference", async () => {
  const { a } = panel({
    line: { ...line, amount_cents: 341_207n },
    matches: [],
    suggestions: [],
    open: [],
    close: [
      {
        label: "Card deposit, Frisco sales of 2026-12-12 to 2026-12-14 (3 days)",
        date: "2026-12-14",
        parts: [{ target: { __kind__: "SalesDeposit", SalesDeposit: { unit_id: 20n, day: "2026-12-12" } }, amount_cents: 341_207n }],
        difference_cents: 0n,
      },
    ],
  });
  fireEvent.click(screen.getByRole("button", { name: "Match" }));
  await waitFor(() => expect(a.match).toHaveBeenCalled());
});
