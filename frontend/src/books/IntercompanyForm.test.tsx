import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AccountTypeKey, NodeKindKey, type AccountView, type NodeView } from "../bindings/organization/organization";
import { buildIntercompany, IntercompanyForm, type CompanyBooks } from "./IntercompanyForm";

const company = (id: bigint, name: string): NodeView => ({ id, name, kind: NodeKindKey.LegalEntity, time_zone: "America/Chicago", archived: false, legal_entity_id: id });
const acct = (id: bigint, entity: bigint, code: string, name: string, bank = false): AccountView => ({
  id,
  legal_entity_id: entity,
  code,
  name,
  archived: false,
  account_type: AccountTypeKey.Asset,
  bank,
});
const A = company(1n, "Bloom Spa LLC");
const B = company(2n, "Bloom Spa Bellevue LLC");
const books: Record<string, CompanyBooks> = {
  "1": {
    company: A,
    accounts: [acct(10n, 1n, "1000", "Chase operating", true), acct(11n, 1n, "1400", "Due from related companies"), acct(12n, 1n, "6510", "Software")],
    units: [{ ...company(5n, "Seattle"), kind: NodeKindKey.Location, legal_entity_id: 1n }],
  },
  "2": {
    company: B,
    accounts: [acct(20n, 2n, "1000", "BECU operating", true), acct(21n, 2n, "2450", "Due to related companies"), acct(22n, 2n, "6510", "Software")],
    units: [{ ...company(6n, "Bellevue"), kind: NodeKindKey.Location, legal_entity_id: 2n }],
  },
};
const f = { date: "2026-12-01", memo: "Share", cents: 180000n, aAccount: "12", aUnit: "5", bAccount: "22", bUnit: "6" };

test("a shared cost becomes Due from in one company and Due to in the other", () => {
  const e = buildIntercompany(f, books["1"], books["2"]);
  if (typeof e === "string") throw new Error(e);
  expect(e.a.lines.map((l) => [l.account_id, l.debit_cents, l.credit_cents])).toEqual([
    [11n, 180000n, 0n],
    [12n, 0n, 180000n],
  ]);
  expect(e.b.lines.map((l) => [l.account_id, l.debit_cents, l.credit_cents])).toEqual([
    [22n, 180000n, 0n],
    [21n, 0n, 180000n],
  ]);
});

test("it explains what is missing", () => {
  expect(buildIntercompany(f, books["1"], books["1"])).toMatch(/two different/);
  expect(buildIntercompany({ ...f, cents: null }, books["1"], books["2"])).toMatch(/amount/);
  const noDueTo = { ...books["2"], accounts: books["2"].accounts.filter((a) => a.code !== "2450") };
  expect(buildIntercompany(f, books["1"], noDueTo)).toMatch(/2450/);
});

test("the form submits both halves once everything is picked", async () => {
  const onSave = vi.fn(async () => {});
  render(<IntercompanyForm companies={[A, B]} booksOf={(id) => books[String(id)]} from={1n} onFrom={vi.fn()} to={2n} onTo={vi.fn()} onSave={onSave} />);
  const submit = screen.getByRole("button", { name: "Submit both for approval" });
  expect(submit).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "1800" } });
  fireEvent.change(screen.getByLabelText("Bloom Spa LLC: account the cost was charged to"), { target: { value: "12" } });
  fireEvent.change(screen.getByLabelText("Bloom Spa Bellevue LLC: expense account"), { target: { value: "22" } });
  fireEvent.change(screen.getByLabelText("Location in Bloom Spa LLC"), { target: { value: "5" } });
  fireEvent.change(screen.getByLabelText("Location in Bloom Spa Bellevue LLC"), { target: { value: "6" } });
  expect(submit).toBeEnabled();
  fireEvent.click(submit);
  await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
  expect(await screen.findByRole("status")).toHaveTextContent("submitted for approval");
});

test("a loan offers only bank accounts", () => {
  render(<IntercompanyForm companies={[A, B]} booksOf={(id) => books[String(id)]} from={1n} onFrom={vi.fn()} to={2n} onTo={vi.fn()} onSave={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "One company lent money to another" }));
  const bank = screen.getByLabelText("Bloom Spa LLC bank");
  expect(bank).toHaveTextContent("1000 Chase operating");
  expect(bank).not.toHaveTextContent("Software");
});
