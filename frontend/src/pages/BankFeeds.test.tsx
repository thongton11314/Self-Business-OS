import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, type BankAccountView, type BankFeedsView } from "../bindings/organization/organization";
import { BankFeeds, type FeedActions } from "./BankFeeds";

const account = (id: bigint, name: string): BankAccountView =>
  ({ id, legal_entity_id: 10n, name, institution: "Sample Bank", last4: "1234", kind: BankAccountKind.Checking, ledger_account_id: 1n, archived: false, units: [], new_lines: 0n }) as BankAccountView;

const accounts = [account(1n, "Operating"), account(2n, "Payroll")];

function show(view: BankFeedsView, canOperate = true) {
  const actions: FeedActions = {
    choices: vi.fn(async () => [
      { provider: "simplefin", id: "ACT-1", name: "Business checking", institution: "Sample Bank", currency: "USD", balance_cents: 152_075n },
      { provider: "simplefin", id: "ACT-2", name: "Card", institution: "Sample Bank", currency: "USD", balance_cents: -30_000n },
      { provider: "plaid", id: "PLAID-CHK", name: "Plaid Checking ending 0000", institution: "First Platypus Bank", currency: "USD", balance_cents: 11_000n },
    ]),
    link: vi.fn(async () => {}),
    unlink: vi.fn(async () => {}),
  };
  render(<BankFeeds accounts={accounts} view={view} canOperate={canOperate} actions={actions} />);
  return actions;
}

test("an accountant links a SimpleFIN or Plaid account to a bank account", async () => {
  const a = show({
    feeds: [{ bank_account_id: 1n, provider: "simplefin", provider_account_id: "ACT-1", provider_name: "Business checking", lines_added: 2n }],
    notes: ["Sample Bank needs you to sign in again"],
  });
  expect(screen.getByText(/SimpleFIN: Business checking · 2 lines so far/)).toBeInTheDocument();
  expect(screen.getByText("Sample Bank needs you to sign in again")).toBeInTheDocument();
  expect(screen.getByText("Not read yet.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Link accounts from a bank feed" }));
  const pick = await screen.findByLabelText("Feed account for Payroll");
  // An account already linked elsewhere isn't offered again.
  expect(screen.queryByRole("option", { name: /Business checking/ })).toBeNull();
  expect(screen.getAllByRole("option", { name: /Plaid · First Platypus Bank/ })).toHaveLength(1);
  fireEvent.change(pick, { target: { value: "simplefin:ACT-2" } });
  await waitFor(() => expect(a.link).toHaveBeenCalledWith(2n, expect.objectContaining({ id: "ACT-2" })));
  fireEvent.change(screen.getByLabelText("Feed account for Payroll"), { target: { value: "plaid:PLAID-CHK" } });
  await waitFor(() => expect(a.link).toHaveBeenCalledWith(2n, expect.objectContaining({ provider: "plaid", id: "PLAID-CHK" })));
  fireEvent.click(screen.getByRole("button", { name: "Stop the feed for Operating" }));
  expect(a.unlink).toHaveBeenCalledWith(1n);
});

test("readers see feeds and errors without the controls", () => {
  show({ feeds: [], notes: [], last_error: "SimpleFIN answered 500; the next run tries again", last_read_ns: 1_778_425_200_000_000_000n }, false);
  expect(screen.getByRole("alert")).toHaveTextContent("SimpleFIN answered 500");
  expect(screen.queryByRole("button")).toBeNull();
  expect(screen.getAllByText("File import only")).toHaveLength(2);
});
