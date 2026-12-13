import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api } from "../api/organization";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { FileKind, RecordKind, ShareLinkState, ShareOutcome, type FileView } from "../bindings/organization/organization";
import { SharedFilesPage, takeShareCode } from "../pages/SharedFilesPage";
import { Attachments } from "./Attachments";
import { sizeText } from "./save";
import { ShareFilesTab } from "./ShareFilesTab";

const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const file = (id: bigint, name: string): FileView => ({
  id,
  node_id: 5n,
  kind: FileKind.Document,
  name,
  mime: "application/pdf",
  size: 2048n,
  stored: true,
  created_at_ns: 0n,
});

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

test("sizes read plainly", () => {
  expect(sizeText(500n)).toBe("500 B");
  expect(sizeText(2048n)).toBe("2 KB");
  expect(sizeText(1_572_864n)).toBe("1.5 MB");
});

test("a link is made from picked files, shown once, and can be turned off", async () => {
  const create = vi.fn(async () => okr({ id: 1n, link: "https://x.icp0.io/share#" + "c".repeat(64) }));
  const revoke = vi.fn(async () => okr(null));
  const api = {
    company_files: async () => okr([file(1n, "bank.pdf"), file(2n, "ledger.pdf")]),
    list_share_links: async () =>
      okr([
        {
          id: 1n,
          label: "Tax files",
          created_by: "acct",
          created_at_ns: 0n,
          expires_at_ns: 1_000_000_000n,
          state: ShareLinkState.Active,
          files: [{ file_id: 1n, name: "bank.pdf" }],
          downloads: 2,
          refused: 1,
        },
      ]),
    create_share_link: create,
    revoke_share_link: revoke,
    share_link_log: async () => okr([{ file_name: "bank.pdf", principal: "visitor", outcome: ShareOutcome.Revoked, at_ns: 0n }]),
  } as unknown as Api;
  render(wrap(<ShareFilesTab api={api} entity={9n} />));
  fireEvent.click(await screen.findByLabelText(/bank\.pdf/));
  fireEvent.change(screen.getByPlaceholderText("2026 tax files"), { target: { value: "Tax files" } });
  fireEvent.click(screen.getByRole("button", { name: /Make link \(1 file\)/ }));
  expect(await screen.findByText(/shown once/)).toHaveTextContent("#" + "c".repeat(64));
  expect(create).toHaveBeenCalledWith(expect.objectContaining({ label: "Tax files", days: 7 }));
  expect(screen.getByText("(1 refused)")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Log" }));
  expect(await screen.findByText(/Refused: turned off/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Turn off" }));
  await waitFor(() => expect(revoke).toHaveBeenCalledWith(1n));
});

test("attachments list, attach and remove", async () => {
  const attach = vi.fn(async () => okr(3n));
  const detach = vi.fn(async () => okr(null));
  const api = {
    list_attachments: async () => okr([{ id: 7n, file: file(1n, "receipt.pdf"), attached_by: "a", attached_at_ns: 0n }]),
    company_files: async () => okr([file(1n, "receipt.pdf"), file(2n, "contract.pdf")]),
    attach_file: attach,
    detach_file: detach,
  } as unknown as Api;
  render(wrap(<Attachments api={api} kind={RecordKind.Invoice} recordId={4n} entity={9n} canEdit />));
  expect(await screen.findByText(/receipt\.pdf/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Attach a file" }));
  const select = screen.getByLabelText("File to attach");
  await screen.findByRole("option", { name: "contract.pdf" });
  expect(screen.queryByRole("option", { name: "receipt.pdf" })).not.toBeInTheDocument();
  fireEvent.change(select, { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Attach" }));
  await waitFor(() => expect(attach).toHaveBeenCalledWith(2n, RecordKind.Invoice, 4n));
  fireEvent.click(screen.getByRole("button", { name: "Remove receipt.pdf" }));
  await waitFor(() => expect(detach).toHaveBeenCalledWith(7n));
});

test("the share page asks to sign in, then lists the files", async () => {
  window.location.hash = "#" + "d".repeat(64);
  expect(takeShareCode()).toBe("d".repeat(64));
  const base = { signIn: vi.fn(), signOut: vi.fn() };
  const { unmount } = render(
    wrap(
      <AuthValueProvider value={{ ...base, state: "signed-out" } as Auth}>
        <SharedFilesPage />
      </AuthValueProvider>,
    ),
  );
  expect(screen.getByText(/You don't need an account/)).toBeInTheDocument();
  unmount();
  const api = {
    view_shared_files: async () =>
      okr({ company_name: "Company A", label: "Tax files", expires_at_ns: 0n, files: [{ file_id: 1n, name: "bank.pdf", mime: "application/pdf", size: 10n }] }),
  } as unknown as Api;
  render(
    wrap(
      <AuthValueProvider value={{ ...base, state: "signed-in", api } as Auth}>
        <SharedFilesPage />
      </AuthValueProvider>,
    ),
  );
  expect(await screen.findByText("Tax files")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Download" })).toBeInTheDocument();
  sessionStorage.clear();
});
