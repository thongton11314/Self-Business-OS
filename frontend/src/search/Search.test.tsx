import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { HitKindKey, type AuditRowView, type PersonView, type SearchHit } from "../bindings/organization/organization";
import { AuditSearchView, exportCsv, toQuery } from "./AuditPage";
import { Comments } from "./Comments";
import { csvCell } from "./csv";
import { Results, SearchView } from "./SearchPage";
import { loadVietnamese, setLanguage } from "../i18n";

function withRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const Ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const row = (id: number, action = "bill.approve"): AuditRowView => ({
  id: BigInt(id),
  at_ns: 1_797_000_000_000_000_000n,
  actor: "aaaaa-aaaaa",
  actor_name: "Mai",
  node_id: 3n,
  node_name: "Location 1",
  action,
  record: `bill:${id}`,
  denied: false,
  changed: true,
});

test("CSV cells are quoted and formulas made plain", () => {
  expect(csvCell("plain")).toBe("plain");
  expect(csvCell('say "hi", ok')).toBe('"say ""hi"", ok"');
  expect(csvCell("=HYPERLINK(1)")).toBe("'=HYPERLINK(1)");
  expect(csvCell("-1")).toBe("'-1");
});

test("filters become a search with blank fields left out", () => {
  const q = toQuery({ action: " bill. ", actor: "", record: "", from: "2026-12-01", to: "", deniedOnly: true });
  expect(q.action).toBe("bill.");
  expect(q.actor).toBeUndefined();
  expect(q.from_ns).toBeGreaterThan(0n);
  expect(q.to_ns).toBeUndefined();
  expect(q.denied_only).toBe(true);
});

test("export pages through the search and stops at the cap", async () => {
  const audit_search = vi
    .fn()
    .mockResolvedValueOnce(Ok({ rows: [row(5), row(4)], next: 4n }))
    .mockResolvedValueOnce(Ok({ rows: [row(3)], next: undefined }));
  const all = await exportCsv({ audit_search }, { action: "", actor: "", record: "", from: "", to: "", deniedOnly: false });
  expect(all.rows).toBe(3);
  expect(all.capped).toBe(false);
  expect(all.csv.split("\r\n")[0]).toBe("When,Who,Principal,Action,Record,Place,Outcome,Changed data");
  expect(audit_search.mock.calls[1][0].before_id).toBe(4n);

  const more = vi.fn().mockResolvedValue(Ok({ rows: [row(9), row(8)], next: 8n }));
  const capped = await exportCsv({ audit_search: more }, { action: "", actor: "", record: "", from: "", to: "", deniedOnly: false }, 2);
  expect(capped).toMatchObject({ rows: 2, capped: true });
});

test("the audit search shows events and loads more", async () => {
  const audit_search = vi
    .fn()
    .mockResolvedValueOnce(Ok({ rows: [row(2)], next: 2n }))
    .mockResolvedValueOnce(Ok({ rows: [row(1, "access.grant")], next: undefined }));
  withRouter(<AuditSearchView api={{ audit_search }} />);
  expect(await screen.findByText("bill:2")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText("access.grant")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
});

test("without audit.read the page says who it is for", async () => {
  const audit_search = vi.fn().mockResolvedValue({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "audit.read" } });
  withRouter(<AuditSearchView api={{ audit_search }} />);
  expect(await screen.findByText(/The audit trail is for the owner/)).toBeInTheDocument();
});

const hits: SearchHit[] = [
  { kind: HitKindKey.Bill, id: 1n, title: "Acme Supply $1,250.00", detail: "Due 2026-12-20", node_id: 3n },
  { kind: HitKindKey.Person, id: 2n, title: "Mai Tran", detail: "Manager" },
  { kind: HitKindKey.File, id: 3n, title: "lease.pdf", detail: "application/pdf" },
];

test("results are grouped by kind and link to their screens", async () => {
  withRouter(<Results hits={hits} />);
  expect(await screen.findByRole("region", { name: "People" })).toHaveTextContent("Mai Tran");
  expect(screen.getByRole("link", { name: "Acme Supply $1,250.00" })).toHaveAttribute("href", "/bills");
  expect(screen.getByRole("region", { name: "Files" })).toHaveTextContent("lease.pdf");
  expect(screen.queryByRole("region", { name: "Invoices" })).not.toBeInTheDocument();
});

test("search waits for two characters", async () => {
  const search_everything = vi.fn().mockResolvedValue(Ok([]));
  withRouter(<SearchView api={{ search_everything }} />);
  const box = await screen.findByRole("textbox", { name: "Search everything" });
  fireEvent.change(box, { target: { value: "a" } });
  expect(screen.getByRole("button", { name: "Search" })).toBeDisabled();
  fireEvent.change(box, { target: { value: "acme" } });
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByText("Nothing you can see matches.")).toBeInTheDocument();
  expect(search_everything).toHaveBeenCalledWith("acme");
});

const mai: PersonView = { id: 7n, display_name: "Mai", principal: "ccccc-ccccc", jobs: [], can_manage: false };
const unlinked: PersonView = { id: 8n, display_name: "Lan", jobs: [], can_manage: false };

test("a mention names the person and sends their id", async () => {
  const add_comment = vi.fn().mockResolvedValue(Ok({ comment: { id: 1n, record: "bill:4", author_name: "Owner", body: "x", at_ns: 1n, mine: true }, told: 1 }));
  const api = {
    comments: vi.fn().mockResolvedValue(Ok([])),
    list_people: vi.fn().mockResolvedValue(Ok([mai, unlinked])),
    add_comment,
  };
  withRouter(<Comments api={api} record="bill:4" />);
  expect(await screen.findByText("No comments yet.")).toBeInTheDocument();
  const pick = await screen.findByRole("combobox", { name: "Mention someone" });
  // Only people who have signed in can be named.
  expect(screen.queryByRole("option", { name: "Lan" })).not.toBeInTheDocument();
  fireEvent.change(pick, { target: { value: "7" } });
  const box = screen.getByRole("textbox", { name: "New comment" });
  expect(box).toHaveValue("@Mai ");
  fireEvent.change(box, { target: { value: "@Mai please check the total" } });
  fireEvent.click(screen.getByRole("button", { name: "Comment" }));
  await waitFor(() => expect(add_comment).toHaveBeenCalledWith("bill:4", "@Mai please check the total", BigUint64Array.from([7n])));
  expect(await screen.findByText("1 of 1 named person was told.")).toBeInTheDocument();
});

test("without people.read nobody can be named, but comments still work", async () => {
  const api = {
    comments: vi.fn().mockResolvedValue(Ok([{ id: 1n, record: "bill:4", author_name: "Mai", body: "Paid by card", at_ns: 1_797_000_000_000_000_000n, mine: false }])),
    list_people: vi.fn().mockResolvedValue({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "people.read" } }),
    add_comment: vi.fn(),
  };
  withRouter(<Comments api={api} record="bill:4" />);
  expect(await screen.findByText("Paid by card")).toBeInTheDocument();
  expect(screen.queryByRole("combobox", { name: "Mention someone" })).not.toBeInTheDocument();
});

test("in Vietnamese, the audit search reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    const audit_search = vi.fn().mockResolvedValue(Ok({ rows: [], next: undefined }));
    withRouter(<AuditSearchView api={{ audit_search }} />);
    expect(await screen.findByText("Không có sự kiện nào phù hợp.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Tìm kiếm" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
