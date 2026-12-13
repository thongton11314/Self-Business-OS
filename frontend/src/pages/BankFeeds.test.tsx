import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { BankAccountKind, type BankAccountView, type BankFeedsView } from "../bindings/organization/organization";
import { BankFeeds, type FeedActions } from "./BankFeeds";

const account = (id: bigint, name: string): BankAccountView =>
  ({ id, legal_entity_id: 10n, name, institution: "Sample Bank", last4: "1234", kind: BankAccountKind.Checking, ledger_account_id: 1n, archived: false, units: [], new_lines: 0n }) as BankAccountView;

const accounts = [account(1n, "Operating"), account(2n, "Payroll")];

function show(view: BankFeedsView, canOperate = true) {
  const actions: FeedActions = {
    choices: vi.fn(async () => [
      { id: "ACT-1", name: "Business checking", institution: "Sample Bank", currency: "USD", balance_cents: 152_075n },
      { id: "ACT-2", name: "Card", institution: "Sample Bank", currency: "USD", balance_cents: -30_000n },
    ]),
    link: vi.fn(async () => {}),
    unlink: vi.fn(async () => {}),
  };
  render(<BankFeeds accounts={accounts} view={view} canOperate={canOperate} actions={actions} />);
  return actions;
}

test("an accountant links a SimpleFIN account to a bank account", async () => {
  const a = show({ feeds: [{ bank_account_id: 1n, provider: "simplefin", provider_account_id: "ACT-1", provider_name: "Business checking", lines_added: 2n }], notes: ["Sample Bank needs you to sign in again"] });
  expect(screen.getByText(/Business checking · 2 lines so far/)).toBeInTheDocument();
  expect(screen.getByText("Sample Bank needs you to sign in again")).toBeInTheDocument();
  expect(screen.getByText("Not read yet.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Link accounts from SimpleFIN" }));
  const pick = await screen.findByLabelText("SimpleFIN account for Payroll");
  // An account already linked elsewhere isn't offered again.
  expect(screen.queryByRole("option", { name: /Business checking/ })).toBeNull();
  fireEvent.change(pick, { target: { value: "ACT-2" } });
  await waitFor(() => expect(a.link).toHaveBeenCalledWith(2n, expect.objectContaining({ id: "ACT-2" })));
  fireEvent.click(screen.getByRole("button", { name: "Stop the feed for Operating" }));
  expect(a.unlink).toHaveBeenCalledWith(1n);
});

test("readers see feeds and errors without the controls", () => {
  show({ feeds: [], notes: [], last_error: "SimpleFIN answered 500; the next run tries again", last_read_ns: 1_778_425_200_000_000_000n }, false);
  expect(screen.getByRole("alert")).toHaveTextContent("SimpleFIN answered 500");
  expect(screen.queryByRole("button")).toBeNull();
  expect(screen.getAllByText("File import only")).toHaveLength(2);
});
