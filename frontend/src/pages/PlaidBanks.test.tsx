import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { IntegrationsView, PlaidBankView } from "../bindings/organization/organization";
import { plaidReady } from "./IntegrationsPage";
import { PlaidBanksList, type PlaidActions } from "./PlaidBanks";
import { pressable } from "../test-utils";

const bank = (b: Partial<PlaidBankView> = {}): PlaidBankView => ({
  item_id: "ITEM-1",
  institution: "First Platypus Bank",
  sandbox: true,
  accounts: [{ id: "PLAID-CHK", name: "Plaid Checking ending 0000", institution: "First Platypus Bank", currency: "USD", balance_cents: 11_000n }],
  ...b,
});

function show(banks: PlaidBankView[]) {
  const actions: PlaidActions = { connect: vi.fn(async () => true), remove: vi.fn(async () => {}) };
  render(<PlaidBanksList banks={banks} actions={actions} />);
  return actions;
}

test("connected banks show their accounts, wait and errors, and can be removed", async () => {
  const a = show([
    bank(),
    bank({ item_id: "ITEM-2", institution: "Live Bank", sandbox: false, starts_at_ns: 1_778_425_200_000_000_000n }),
    bank({ item_id: "ITEM-3", institution: "Old Bank", last_error: "Plaid: sign in again (ITEM_LOGIN_REQUIRED)." }),
  ]);
  expect(screen.getAllByText("test data")).toHaveLength(2);
  expect(screen.getAllByText(/Plaid Checking ending 0000/)).toHaveLength(3);
  expect(screen.getByText(/Starts reading .* \(remove it to cancel\)/)).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("ITEM_LOGIN_REQUIRED");
  fireEvent.click(screen.getByRole("button", { name: "Remove Live Bank" }));
  await waitFor(() => expect(a.remove).toHaveBeenCalledWith("ITEM-2"));
  fireEvent.click(await pressable("Connect a bank"));
  await waitFor(() => expect(a.connect).toHaveBeenCalled());
});

test("a failed connection shows Plaid's message", async () => {
  const actions: PlaidActions = { connect: vi.fn(async () => Promise.reject(new Error("Plaid: invalid keys (INVALID_API_KEYS)."))), remove: vi.fn() };
  render(<PlaidBanksList banks={[]} actions={actions} />);
  expect(screen.getByText("No banks yet.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Connect a bank" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("INVALID_API_KEYS");
});

test("banks can be connected only once a Plaid key has started", () => {
  const v = (c: Partial<IntegrationsView["cards"][number]>): IntegrationsView => ({
    cards: [{ service: "plaid", name: "Bank feeds (Plaid)", needs_sender: false, connected: false, ...c }],
    emails_queued: 0n,
    emails_failed: 0n,
  });
  expect(plaidReady(v({}))).toBe(false);
  expect(plaidReady(v({ connected: true, starts_at_ns: 1n }))).toBe(false);
  expect(plaidReady(v({ connected: true }))).toBe(true);
});
