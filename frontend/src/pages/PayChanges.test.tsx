import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { JobChangeKind, type PayDetailsView, type PayrollDashboardView } from "../bindings/organization/organization";
import type { Vault } from "../people/Sensitive";
import { openPayDetails, payChanges, PeriodChanges, type OpenedPay } from "./PayChanges";

const copy = (saved_on: string, v = 1) => ({ hr_version: v, hr_ciphertext: new TextEncoder().encode(saved_on), saved_at_ns: 0n, saved_on });

const details: PayDetailsView = {
  can_open: true,
  people: [
    { person_id: 1n, person_name: "Ann", pay_type: "hourly", changed_in_period: true, copies: [copy("2026-11-07"), copy("2026-12-09", 2)] },
    { person_id: 2n, person_name: "Bo", pay_type: "hourly", changed_in_period: true, copies: [copy("2026-12-08")] },
    { person_id: 3n, person_name: "Cy", pay_type: "salary", changed_in_period: true, copies: [copy("2026-11-01"), copy("2026-12-10")] },
  ],
  job_changes: [{ person_id: 2n, person_name: "Bo", kind: JobChangeKind.Started, date: "2026-12-08", place_name: "Location 1" }],
};

const fields: Record<string, { pay_cents?: number; pay_per?: "hour" | "year"; home_address?: string }> = {
  "2026-11-07": { pay_cents: 2000, pay_per: "hour" },
  "2026-12-09": { pay_cents: 2200, pay_per: "hour" },
  "2026-12-08": { pay_cents: 1800, pay_per: "hour" },
  "2026-11-01": { pay_cents: 5_200_000, pay_per: "year", home_address: "a" },
  "2026-12-10": { pay_cents: 5_200_000, pay_per: "year", home_address: "b" },
};

const vault: Vault = {
  seal: async () => new Uint8Array(),
  key: vi.fn(async (_api, t) => ({ vetKey: "k", version: t === "me" ? 1 : (t.version ?? 1) })),
  open: (_k, ct) => fields[new TextDecoder().decode(ct)],
};

const dash = { start: "2026-12-07", end: "2026-12-13" } as PayrollDashboardView;

test("pay changes list raises and first pay, and skip saves that changed only other details", async () => {
  const o = await openPayDetails({} as never, 10n, details, vault);
  expect(vault.key).toHaveBeenCalledTimes(2);
  const rows = payChanges(o, dash.start, dash.end);
  expect(rows.map((r) => [r.name, r.first, r.before?.pay_cents, r.after?.pay_cents])).toEqual([
    ["Ann", false, 2000, 2200],
    ["Bo", true, undefined, 1800],
  ]);
});

test("without the HR key only the fact of a change shows", () => {
  const o: OpenedPay = { details: { ...details, can_open: false, people: details.people.map((p) => ({ ...p, copies: [] })) }, opened: [] };
  expect(payChanges(o, dash.start, dash.end).map((r) => r.name)).toEqual(["Ann", "Bo", "Cy"]);
});

test("the section opens changes on request", async () => {
  const load = vi.fn(async () => openPayDetails({} as never, 10n, details, vault));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PeriodChanges dash={dash} load={load} />
    </QueryClientProvider>,
  );
  expect(load).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Show pay and job changes" }));
  expect(await screen.findByText(/Bo: started 2026-12-08 at Location 1/)).toBeInTheDocument();
  expect(screen.getByText(/Ann: pay changed from \$20.00 per hour to/)).toBeInTheDocument();
  expect(screen.getByText("$22.00 per hour")).toBeInTheDocument();
});
