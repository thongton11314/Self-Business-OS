import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { RoleKey, type BulkInviteResult, type BulkInviteRow } from "../bindings/organization/organization";
import { BulkInvites, excelDate, toRows } from "./BulkInvites";

const CSV = "Email,Role,Place,Mode,Ends\nmia@example.com,Location manager,Bellevue,,\n,,,,\nan@example,Staff,Redmond,,\ncpa@example.com,CPA,Bloom Spa LLC,Oversee,46142\n";

function result(r: BulkInviteRow, problem?: string): BulkInviteResult {
  return { line: r.line, email: r.email, role: RoleKey.Staff, awaiting_approval: false, ...(problem ? { problem } : {}) };
}

test("rows keep their file line, drop blank lines and turn Excel dates into dates", () => {
  expect(excelDate("46142")).toBe("2026-04-30");
  expect(excelDate("2027-01-31")).toBe("2027-01-31");
  const rows = toRows([
    { EMAIL: "a@example.com", " role ": "Staff", Place: "Redmond" },
    { Email: "", Role: "", Place: "" },
    { Email: "b@example.com", Role: "CPA", Place: "Bloom", Ends: "46142" },
  ]);
  expect(rows).toEqual([
    { line: 2, email: "a@example.com", role: "Staff", place: "Redmond", mode: "", ends: "" },
    { line: 4, email: "b@example.com", role: "CPA", place: "Bloom", mode: "", ends: "2026-04-30" },
  ]);
});

test("uploading checks every row, shows what needs a fix, and sends only on Send", async () => {
  const check = vi.fn(async (rows: BulkInviteRow[]) => rows.map((r) => result(r, r.line === 4 ? "Email looks wrong" : undefined)));
  const send = vi.fn(async (rows: BulkInviteRow[], needsApproval: boolean) =>
    rows.map((r) => (r.line === 4 ? result(r, "Email looks wrong") : { ...result(r), invite_id: BigInt(r.line), awaiting_approval: needsApproval })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BulkInvites actions={{ check, send }} />
    </QueryClientProvider>,
  );
  const file = new File([CSV], "new-hires.csv", { type: "text/csv" });
  fireEvent.change(screen.getByLabelText("Choose a file"), { target: { files: [file] } });
  await screen.findByText("2 ready, 1 need a fix");
  expect(check).toHaveBeenCalledTimes(1);
  expect(check.mock.calls[0][0].map((r) => r.line)).toEqual([2, 4, 5]);
  expect(send).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "1 needs a fix" }));
  expect(screen.getByText("Email looks wrong")).toBeTruthy();
  expect(screen.queryByText("mia@example.com")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Send 2 invites" }));
  await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  expect(send.mock.calls[0][1]).toBe(true);
  expect(await screen.findByText(/2 invites sent\./)).toBeTruthy();
  expect(screen.getByText(/1 row was left out\./)).toBeTruthy();
});

test("a file over the row limit is refused before anything is sent", async () => {
  const check = vi.fn(async () => []);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BulkInvites actions={{ check, send: vi.fn() }} />
    </QueryClientProvider>,
  );
  const body = "Email,Role,Place\n" + Array.from({ length: 201 }, (_, i) => `p${i}@example.com,Staff,Redmond`).join("\n");
  fireEvent.change(screen.getByLabelText("Choose a file"), { target: { files: [new File([body], "big.csv")] } });
  expect((await screen.findByRole("alert")).textContent).toContain("at most 200 rows");
  expect(check).not.toHaveBeenCalled();
});
