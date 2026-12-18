import { expect, test } from "vitest";
import { RoleKey } from "../bindings/organization/enums";
import { pageRights } from "./rights";

const leaves = (o: unknown, path = ""): [string, boolean][] =>
  typeof o === "boolean" ? [[path, o]] : Object.entries(o as Record<string, unknown>).flatMap(([k, v]) => leaves(v, path ? `${path}.${k}` : k));

// #739: a Global Admin holds every Owner permission (0088), on every screen.
test("a Global Admin gets everything the owner gets on Bills, Invoices, Books, Reports, Payroll, Pay stubs and Time", () => {
  expect(pageRights([RoleKey.Admin])).toEqual(pageRights([RoleKey.Owner]));
  const owner = leaves(pageRights([RoleKey.Owner]));
  const ownerOnlyMissing = owner.filter(([, v]) => !v).map(([k]) => k);
  // Drafting journals and closing months stay the bookkeeper's work.
  expect(ownerOnlyMissing).toEqual(["books.draft", "books.close"]);
  expect(pageRights([RoleKey.Admin]).bills).toEqual({ enter: true, approve: true, pay: true });
});

test("staff get none of these, and an accountant works bills and invoices", () => {
  expect(leaves(pageRights([RoleKey.Staff])).every(([, v]) => !v)).toBe(true);
  const acc = pageRights([RoleKey.Accountant]);
  expect(acc.bills).toEqual({ enter: true, approve: true, pay: true });
  expect(acc.invoices).toEqual({ work: true, approveCredits: false });
  expect(acc.books.reopen).toBe(false);
});
