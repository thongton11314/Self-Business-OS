import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AccountTypeKey, AskOutcome, NodeKindKey, type AskDraft, type NodeView, type ReceiptDraft } from "../bindings/organization/organization";
import { JournalForm } from "../books/JournalForm";
import { ClaimForm } from "../pages/ExpensesPage";
import { draftForLink, peekDraft, PREPARED, putDraft, takeDraft } from "./drafts";
import { pressable } from "../test-utils";

const journal: AskDraft = {
  __kind__: "Journal",
  Journal: {
    legal_entity_id: 9n,
    entry_date: "2026-12-01",
    memo: "December rent",
    submit: false,
    lines: [
      { account_id: 2n, unit_id: 5n, debit_cents: 250_000n, credit_cents: 0n, memo: "" },
      { account_id: 1n, unit_id: 5n, debit_cents: 0n, credit_cents: 250_000n, memo: "" },
    ],
  },
};
const invoice: AskDraft = {
  __kind__: "Invoice",
  Invoice: { company_id: 9n, draft: { client_id: 4n, memo: "December", lines: [] } },
};

test("a link opens its own draft, and a draft opens once", () => {
  expect(draftForLink("/books?draft=journal", [invoice, journal])).toBe(journal);
  expect(draftForLink("/bills?tab=invoices&draft=invoice", [invoice, journal])).toBe(invoice);
  expect(draftForLink("/reports?kind=pnl", [journal])).toBeUndefined();
  putDraft(journal);
  expect(peekDraft("Invoice")).toBeUndefined();
  expect(takeDraft("Journal")).toBe(journal);
  expect(takeDraft("Journal")).toBeUndefined();
});

const accounts = [
  { id: 1n, legal_entity_id: 9n, code: "1000", name: "Operating bank account", archived: false, account_type: AccountTypeKey.Asset, bank: false },
  { id: 2n, legal_entity_id: 9n, code: "6100", name: "Rent", archived: false, account_type: AccountTypeKey.Expense, bank: false },
];
const units = [{ id: 5n, name: "Location 1", kind: NodeKindKey.Location, time_zone: "America/Chicago", archived: false, legal_entity_id: 9n }];

test("a journal draft fills the form and saves only when the person presses Save", async () => {
  const onSave = vi.fn(async () => {});
  const j = journal.__kind__ === "Journal" ? journal.Journal : undefined;
  render(<JournalForm accounts={accounts} units={units} onSave={onSave} initial={j} />);
  expect(screen.getByText(PREPARED)).toBeInTheDocument();
  expect((screen.getByLabelText("Line 1 debit") as HTMLInputElement).value).toBe("2500.00");
  expect((screen.getByLabelText("Line 2 credit") as HTMLInputElement).value).toBe("2500.00");
  expect(onSave).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: /Save and submit/ }));
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
  await waitFor(() => expect(screen.queryByText(PREPARED)).toBeNull());
});

const nodes: NodeView[] = [{ id: 3n, kind: NodeKindKey.Location, name: "North", parent_id: 2n, time_zone: "America/Chicago", archived: false }];

function claimForm(read: (file: File, location: bigint) => Promise<ReceiptDraft>, onSave = vi.fn(async () => {})) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ClaimForm
        locations={[3n]}
        nodes={nodes}
        loadCategories={async () => [{ account_id: 40n, code: "6400", name: "Meals" }]}
        upload={async () => 77n}
        readReceipt={read}
        onSave={onSave}
        onCancel={() => {}}
      />
    </QueryClientProvider>,
  );
  return onSave;
}

test("a receipt fills the claim; nothing is saved until the person saves", async () => {
  const read = vi.fn(async (): Promise<ReceiptDraft> => ({
    outcome: AskOutcome.Answered,
    message: "",
    vendor: "Corner Cafe",
    amount_cents: 2_350n,
    spent_on: "2026-12-10",
    account_id: 40n,
    note: "Team lunch",
  }));
  const onSave = claimForm(read);
  await screen.findByRole("option", { name: "Meals" });
  const file = new File(["x"], "receipt.jpg", { type: "image/jpeg" });
  fireEvent.change(screen.getByLabelText("Receipt photo"), { target: { files: [file] } });
  fireEvent.click(await pressable("Fill in from the receipt"));
  await screen.findByText(/Filled in by Ask/);
  expect(read).toHaveBeenCalledWith(file, 3n);
  expect((screen.getByLabelText("Amount (USD)") as HTMLInputElement).value).toBe("23.50");
  expect((screen.getByLabelText("Vendor") as HTMLInputElement).value).toBe("Corner Cafe");
  expect((screen.getByLabelText("Date") as HTMLInputElement).value).toBe("2026-12-10");
  expect((screen.getByLabelText("Category") as HTMLSelectElement).value).toBe("40");
  expect(onSave).not.toHaveBeenCalled();
});

test("an unreadable receipt says so and leaves the fields to the person", async () => {
  const read = vi.fn(async (): Promise<ReceiptDraft> => ({
    outcome: AskOutcome.Failed,
    message: "This couldn't be read as a receipt. Fill in the claim by hand.",
    vendor: "",
    note: "",
  }));
  claimForm(read);
  fireEvent.change(screen.getByLabelText("Receipt photo"), { target: { files: [new File(["x"], "r.jpg", { type: "image/jpeg" })] } });
  fireEvent.click(await pressable("Fill in from the receipt"));
  expect(await screen.findByText(/couldn't be read as a receipt/)).toBeInTheDocument();
  expect((screen.getByLabelText("Vendor") as HTMLInputElement).value).toBe("");
});
