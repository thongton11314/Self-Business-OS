import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Api } from "../api/organization";
import { BasisKey, PackageFormat, ReportSheet, type ReportVersionSummary, type SalesTaxRow } from "../bindings/organization/organization";
import { fetchPackage, MonthEndVersions, SalesTaxTable } from "./MonthEnd";

const okr = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function wrap(children: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

async function sha(bytes: Uint8Array) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
}

/** A fake cpa_package serving `bytes` in parts of `size`. */
async function packageApi(bytes: Uint8Array, size: number, digest?: Uint8Array) {
  const h = digest ?? (await sha(bytes));
  const chunks = Math.ceil(bytes.length / size);
  return vi.fn(async (_id: bigint, format: PackageFormat, chunk: number) =>
    okr({
      name: format === PackageFormat.Pdf ? "A-202611-v1-cpa-package.pdf" : "A-202611-v1-cpa-package.xlsx",
      mime: format === PackageFormat.Pdf ? "application/pdf" : "application/vnd.ms-excel",
      size: BigInt(bytes.length),
      chunks,
      sha256: h,
      bytes: bytes.subarray(chunk * size, (chunk + 1) * size),
    }),
  );
}

const row = (state: string, unit: bigint, name: string, sales: bigint, tax: bigint): SalesTaxRow => ({
  state,
  unit_id: unit,
  unit_name: name,
  sales_cents: sales,
  tax_cents: tax,
});

test("sales tax groups locations by state with a total per state", () => {
  render(<SalesTaxTable rows={[row("TX", 1n, "Houston", 10_000n, 825n), row("TX", 2n, "Dallas", 2_000n, 165n), row("", 3n, "Popup", 500n, 0n)]} />);
  const totals = screen.getAllByText("State total");
  expect(totals).toHaveLength(2);
  expect(totals[0].closest("tr")).toHaveTextContent("$120.00");
  expect(totals[0].closest("tr")).toHaveTextContent("$9.90");
  expect(screen.getAllByText("No state")).toHaveLength(2);
});

test("a package in parts is put back together and checked", async () => {
  const bytes = new Uint8Array(10).map((_, i) => i);
  const api = { cpa_package: await packageApi(bytes, 4) } as unknown as Api;
  const f = await fetchPackage(api, 7n, PackageFormat.Pdf);
  expect(api.cpa_package).toHaveBeenCalledTimes(3);
  expect(new Uint8Array(await f.arrayBuffer())).toEqual(bytes);
  expect(f.name).toBe("A-202611-v1-cpa-package.pdf");

  const bad = { cpa_package: await packageApi(bytes, 4, new Uint8Array(32)) } as unknown as Api;
  await expect(fetchPackage(bad, 7n, PackageFormat.Pdf)).rejects.toThrow(/whole/);
});

test("the CPA package is shared by a 7-day link made from both files", async () => {
  const summary = (id: bigint, no: number, superseded: boolean): ReportVersionSummary => ({
    id,
    legal_entity_id: 9n,
    period: 202611,
    version_no: no,
    basis: BasisKey.Accrual,
    signed_off_by: "owner-principal-abc",
    signed_off_at_ns: 1_796_655_600_000_000_000n,
    content_sha256: new Uint8Array(32),
    superseded,
  });
  const create = vi.fn(async () => okr({ id: 3n, link: "https://x.icp0.io/share#" + "c".repeat(64) }));
  let nextFile = 40n;
  const api = {
    list_report_versions: async () => okr([summary(2n, 2, false), summary(1n, 1, true)]),
    get_report_version: async (id: bigint) =>
      okr({
        summary: summary(id, Number(id), id === 1n),
        company_name: "Company A",
        lines: [{ sheet: ReportSheet.Pnl, section: "revenue", code: "4000", name: "Sales", amount_cents: 57_000n }],
        totals: [{ sheet: ReportSheet.Pnl, name: "net_income", amount_cents: 57_000n }],
        tax: [row("TX", 1n, "Houston", 10_000n, 825n)],
      }),
    cpa_package: await packageApi(new Uint8Array([1, 2, 3]), 1_000),
    request_file_upload: vi.fn(async () => okr({ file_id: nextFile++, ticket: new Uint8Array(), expires_at_ns: 0n, already_stored: true, chunk_bytes: 0n, files_canister: undefined })),
    request_file_download: vi.fn(),
    create_share_link: create,
  } as unknown as Api;
  render(wrap(<MonthEndVersions api={api} entity={9n} canShare files={() => ({}) as never} />));
  expect(await screen.findByText(/Company A: Nov 2026, version 2/)).toBeInTheDocument();
  expect(screen.getByText("(superseded)")).toBeInTheDocument();
  expect(screen.getByText("Net income").closest("tr")).toHaveTextContent("$570.00");

  fireEvent.click(screen.getByRole("button", { name: /Share by link/ }));
  expect(await screen.findByText(/Link made/)).toBeInTheDocument();
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({ legal_entity_id: 9n, label: "CPA package Nov 2026 v2", days: 7, file_ids: BigUint64Array.from([40n, 41n]) }),
  );
  await waitFor(() => expect(api.request_file_upload).toHaveBeenCalledTimes(2));
});

test("people who can't share see downloads only", async () => {
  const api = {
    list_report_versions: async () => okr([]),
  } as unknown as Api;
  render(wrap(<MonthEndVersions api={api} entity={9n} canShare={false} />));
  expect(await screen.findByText(/No signed-off months yet/)).toBeInTheDocument();
});
