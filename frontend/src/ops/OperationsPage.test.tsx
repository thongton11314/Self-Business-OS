import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { HostingLevel, RecordTypeKey, RoleKey, type HostingView } from "../bindings/organization/organization";
import { FrozenBanner } from "../shell/Shell";
import { Backups, downloadExport } from "./Backups";
import { bytes, Operations, trillions } from "./OperationsPage";
import { loadVietnamese, setLanguage } from "../i18n";

function wrap(ui: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}
const Ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const T = 1_000_000_000_000n;

const hosting: HostingView = {
  cycles: 4n * T + T / 4n,
  burn_per_day: T / 20n,
  days_left: 85n,
  level: HostingLevel.Watch,
  samples: 7,
  stable_bytes: 3n << 30n,
  heap_bytes: 40n << 20n,
  database_bytes: 12n << 20n,
  freeze: { frozen: false },
};

function api(over: Record<string, unknown> = {}) {
  return {
    hosting_health: vi.fn().mockResolvedValue(Ok(hosting)),
    retention: vi.fn().mockResolvedValue(
      Ok([
        { record_type: RecordTypeKey.Financial, years: 7, floor_years: 7 },
        { record_type: RecordTypeKey.Customers, years: 3, floor_years: 1 },
      ]),
    ),
    session_lengths: vi.fn().mockResolvedValue(
      Ok([
        { role: RoleKey.Owner, hours: 1 },
        { role: RoleKey.Staff, hours: 8 },
      ]),
    ),
    set_freeze: vi.fn().mockResolvedValue(Ok({ frozen: true })),
    code_requirements: vi.fn().mockResolvedValue(Ok({ required: [RoleKey.Admin], pending_off: [] })),
    set_code_requirement: vi.fn().mockResolvedValue(Ok(0n)),
    set_retention: vi.fn().mockResolvedValue(Ok(null)),
    set_session_length: vi.fn().mockResolvedValue(Ok(null)),
    backups: vi.fn().mockResolvedValue(Ok({ runs: [] })),
    set_export_key: vi.fn().mockResolvedValue(Ok(null)),
    start_export: vi.fn(),
    export_chunk: vi.fn(),
    finish_export: vi.fn(),
    cycle_topup: vi.fn().mockResolvedValue({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "only the owner" } }),
    save_cycle_topup: vi.fn(),
    ...over,
  };
}

test("numbers read as cycles and sizes", () => {
  expect(trillions(4n * T + T / 4n)).toBe("4.25T");
  expect(trillions(T / 20n)).toBe("0.05T");
  expect(bytes(3n << 30n)).toBe("3.0 GiB");
  expect(bytes(1500n)).toBe("2 KiB");
});

test("hosting health shows the 90-day alert", async () => {
  wrap(<Operations api={api()} isOwner={false} />);
  expect(await screen.findByText(/Under 90 days of cycles left/)).toBeInTheDocument();
  expect(screen.getByText("4.25T")).toBeInTheDocument();
  expect(screen.getByText("85")).toBeInTheDocument();
  // Admins see the freeze, but only the owner gets the switch.
  expect(screen.getByText("Only the owner can freeze or unfreeze the app.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Freeze the app" })).not.toBeInTheDocument();
});

test("the owner freezes with a reason", async () => {
  const a = api();
  wrap(<Operations api={a} isOwner />);
  fireEvent.change(await screen.findByRole("textbox", { name: "Reason" }), { target: { value: "lost laptop" } });
  fireEvent.click(screen.getByRole("button", { name: "Freeze the app" }));
  await waitFor(() => expect(a.set_freeze).toHaveBeenCalledWith(true, "lost laptop"));
});

test("retention below the floor can't be saved", async () => {
  const a = api();
  wrap(<Operations api={a} isOwner />);
  const fin = await screen.findByRole("spinbutton", { name: "Financial records years" });
  fireEvent.change(fin, { target: { value: "5" } });
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  fireEvent.change(fin, { target: { value: "10" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(a.set_retention).toHaveBeenCalledWith(RecordTypeKey.Financial, 10));
});

test("session length changes per role", async () => {
  const a = api();
  wrap(<Operations api={a} isOwner />);
  fireEvent.change(await screen.findByRole("combobox", { name: "Owner" }), { target: { value: "4" } });
  await waitFor(() => expect(a.set_session_length).toHaveBeenCalledWith(RoleKey.Owner, 4));
});

test("App health and Security each hold their own cards (0102)", async () => {
  const { unmount } = wrap(<Operations api={api()} isOwner part="health" />);
  expect(await screen.findByRole("heading", { name: "Read-only freeze" })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Hosting health" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Session length" })).not.toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Authenticator codes" })).not.toBeInTheDocument();
  unmount();
  wrap(<Operations api={api()} isOwner part="security" />);
  expect(await screen.findByRole("heading", { name: "Session length" })).toBeInTheDocument();
  expect(await screen.findByRole("heading", { name: "Authenticator codes" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Read-only freeze" })).not.toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Hosting health" })).not.toBeInTheDocument();
});

test("without admin access the page says so", async () => {
  wrap(<Operations api={api({ hosting_health: vi.fn().mockResolvedValue({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "org.manage" } }) })} isOwner={false} />);
  expect(await screen.findByText("Operations are for admins and the owner.")).toBeInTheDocument();
});

test("the freeze banner gives the reason", () => {
  render(<FrozenBanner reason="lost laptop" />);
  expect(screen.getByRole("status")).toHaveTextContent("read-only for now");
  expect(screen.getByRole("status")).toHaveTextContent("Reason: lost laptop");
});

test("an export downloads every chunk in order, retrying a failed one", async () => {
  const started = { run: { id: 5n, chunks: 3, started_at_ns: 0n, plain_bytes: 10n, file_bytes: 20n, open: true }, header: new Uint8Array([1]) };
  const export_chunk = vi
    .fn()
    .mockResolvedValueOnce(Ok(new Uint8Array([2])))
    .mockRejectedValueOnce(new Error("network"))
    .mockResolvedValueOnce(Ok(new Uint8Array([3])))
    .mockResolvedValueOnce(Ok(new Uint8Array([4])));
  const seen: number[] = [];
  const parts = await downloadExport({ export_chunk }, started, (n) => seen.push(n));
  expect(parts.map((p) => p[0])).toEqual([1, 2, 3, 4]);
  expect(seen).toEqual([1, 2, 3]);
  expect(export_chunk).toHaveBeenNthCalledWith(3, 5n, 1);
});

test("the owner adds their export key; others are told to wait for it", async () => {
  const a = api();
  wrap(<Backups api={a} isOwner />);
  fireEvent.change(await screen.findByRole("textbox", { name: "Age public key" }), { target: { value: "age1abc" } });
  fireEvent.click(screen.getByRole("button", { name: "Save key" }));
  await waitFor(() => expect(a.set_export_key).toHaveBeenCalledWith("age1abc"));
  wrap(<Backups api={api()} isOwner={false} />);
  expect(await screen.findByText("The owner hasn't added their export key yet.")).toBeInTheDocument();
});

test("in Vietnamese, operations read in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    wrap(<Operations api={api()} isOwner={false} />);
    expect(await screen.findByText("Tình trạng máy chủ")).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
