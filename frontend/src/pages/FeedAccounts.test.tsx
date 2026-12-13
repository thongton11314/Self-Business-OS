import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeKindKey, type FeedAccountCompanyView, type NodeView } from "../bindings/organization/organization";
import { FeedAccountsList } from "./FeedAccounts";

const company = (id: bigint, name: string) => ({ id, name, kind: NodeKindKey.LegalEntity, archived: false }) as unknown as NodeView;

const acct = (a: Partial<FeedAccountCompanyView> & { id: string }): FeedAccountCompanyView => ({
  provider: "simplefin",
  account: { id: a.id, name: "Business checking", institution: "Sample Bank", currency: "USD", balance_cents: 152_075n },
  ...a,
});

test("each feed account is given to a company, or taken back", async () => {
  const assign = vi.fn(async () => {});
  render(
    <FeedAccountsList
      accounts={[acct({ id: "ACT-1" }), acct({ id: "PLAID-CHK", provider: "plaid", legal_entity_id: 2n, bank_account_id: 7n })]}
      companies={[company(2n, "Alpha LLC"), company(3n, "Beta LLC")]}
      assign={assign}
    />,
  );
  const selects = screen.getAllByRole("combobox");
  expect(selects[0]).toHaveValue("");
  expect(selects[1]).toHaveValue("2");
  expect(screen.getByText(/Plaid · \$1,520\.75 · linked/)).toBeInTheDocument();
  fireEvent.change(selects[0], { target: { value: "3" } });
  await waitFor(() => expect(assign).toHaveBeenCalledWith("simplefin", "ACT-1", 3n));
  fireEvent.change(selects[0], { target: { value: "" } });
  await waitFor(() => expect(assign).toHaveBeenCalledWith("simplefin", "ACT-1", undefined));
});

test("a refused change shows why", async () => {
  const assign = vi.fn(async () => Promise.reject(new Error("that feed account fills a bank account: unlink it there first")));
  render(<FeedAccountsList accounts={[acct({ id: "ACT-1", legal_entity_id: 2n })]} companies={[company(2n, "Alpha LLC"), company(3n, "Beta LLC")]} assign={assign} />);
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "3" } });
  expect(await screen.findByRole("alert")).toHaveTextContent("unlink it there first");
});

test("no accounts yet says when they appear", () => {
  render(<FeedAccountsList accounts={[]} companies={[]} assign={vi.fn()} />);
  expect(screen.getByText(/No feed accounts yet/)).toBeInTheDocument();
});
