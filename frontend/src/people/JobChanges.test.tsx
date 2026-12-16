import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { ChangeBand, ChangeKindKey, ChangeStatus, HistoryEventKind, PayTypeKey, RoleKey, type JobChangeRequestView, type JobTitleView, type PersonView } from "../bindings/organization/organization";
import { translate } from "../i18n";
import { bandChip, ChangesScreen, MyChangesScreen, PersonHistoryScreen, statusChip, whoApproves } from "./JobChanges";
import type { Vault } from "./Sensitive";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const t = ((k: string, v?: Record<string, unknown>) => translate("en", k as never, v as never)) as never;

const enc = (v: unknown) => new TextEncoder().encode(JSON.stringify(v));
const vault: Vault = {
  seal: vi.fn(async (_api, id, f) => enc({ id: new TextDecoder().decode(id), f })),
  key: vi.fn(async (_api, target) => ({ vetKey: "k", version: target === "me" ? 1 : (target.version ?? 3) })),
  open: vi.fn((_k, ct: Uint8Array) => JSON.parse(new TextDecoder().decode(ct))),
};

const title = (id: bigint, name: string): JobTitleView => ({ id, name, archived: false, billable: false, default_role: RoleKey.Staff, pay_type: PayTypeKey.Hourly });

const person = {
  id: 7n,
  display_name: "Linh",
  can_manage: true,
  jobs: [
    {
      id: 70n,
      person_id: 7n,
      company_id: 1n,
      location_id: 2n,
      job_title_id: 10n,
      job_title: "Nail tech",
      title_archived: false,
      pay_type: PayTypeKey.Hourly,
      start_date: "2026-01-05",
      current: true,
    },
  ],
} as unknown as PersonView;

const change = (more: Partial<JobChangeRequestView> = {}): JobChangeRequestView => ({
  id: 5n,
  job_id: 70n,
  person_id: 7n,
  person_name: "Linh",
  company_id: 1n,
  place_id: 2n,
  place: "Location 1",
  kind: ChangeKindKey.Pay,
  status: ChangeStatus.Waiting,
  band: ChangeBand.Inside,
  needs_owner: false,
  backdated: false,
  has_pay: true,
  effective_date: "2027-01-01",
  reason: "Six months in",
  requested_by: "Mai",
  requested_at_ns: 0n,
  can_decide: true,
  can_cancel: true,
  ...more,
});

test("chips and the who-approves line follow the rules on board 96", () => {
  expect(statusChip({ status: ChangeStatus.Waiting, needs_owner: true }, t).text).toBe("Waiting for the owner");
  expect(statusChip({ status: ChangeStatus.Waiting, needs_owner: false }, t).text).toBe("Waiting for HR");
  expect(statusChip({ status: ChangeStatus.Applied, needs_owner: false }, t).tone).toBe("good");
  expect(bandChip(ChangeBand.Outside, t)?.text).toBe("Outside the title's range");
  expect(bandChip(ChangeBand.Unchanged, t)).toBeUndefined();
  expect(whoApproves(ChangeBand.Inside, false, t)).toBe("HR approves it.");
  expect(whoApproves(ChangeBand.Outside, false, t)).toMatch(/owner approves/);
  expect(whoApproves(ChangeBand.Inside, true, t)).toMatch(/payroll is told/);
});

test("a manager asks for a raise: the amount is sealed to the HR key and the band chip shows", async () => {
  const api = {
    hr_key_version: vi.fn(async () => okv(3)),
    job_change_band: vi.fn(async () => okv(ChangeBand.Inside)),
    request_job_change: vi.fn(async () => okv(5n)),
    person_history: vi.fn(async () => okv([])),
  };
  wrap(<PersonHistoryScreen api={api as never} person={person} titles={[title(10n, "Nail tech"), title(11n, "Lead tech")]} canRequest vault={vault} />);
  fireEvent.click(screen.getByRole("button", { name: "Request a change" }));
  fireEvent.change(screen.getByLabelText("New pay per hour"), { target: { value: "22.50" } });
  expect(await screen.findByText("Inside the title's range")).toBeInTheDocument();
  expect(api.job_change_band).toHaveBeenCalledWith(70n, null, null, 2250n);
  fireEvent.change(screen.getByLabelText("Takes effect"), { target: { value: "2027-01-01" } });
  fireEvent.change(screen.getByLabelText("Reason"), { target: { value: "Six months in" } });
  expect(screen.getByText("HR approves it.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Send for approval" }));
  await waitFor(() => expect(api.request_job_change).toHaveBeenCalled());
  const input = (api.request_job_change.mock.calls[0] as unknown as [{ new_pay: { cents: bigint; hr_version: number; ciphertext: Uint8Array } }])[0];
  expect(input).toMatchObject({ job_id: 70n, kind: ChangeKindKey.Pay, effective_date: "2027-01-01", reason: "Six months in", new_pay: { cents: 2250n, hr_version: 3 } });
  expect(JSON.parse(new TextDecoder().decode(input.new_pay.ciphertext))).toEqual({ id: "hr:1:v3", f: { pay_cents: 2250, pay_per: "hour" } });
});

test("HR approves: the browser seals the person's record with the new pay and sends the base it read", async () => {
  const api = {
    waiting_job_changes: vi.fn(async () => okv([change({ pay_hr_version: 3, pay_ciphertext: enc({ pay_cents: 2250, pay_per: "hour" }) })])),
    person_sensitive: vi.fn(async () =>
      okv([{ person_id: 7n, company_id: 1n, hr_version: 3, hr_can_open: true, updated_at_ns: 42n, hr_ciphertext: enc({ pay_cents: 2000, pay_per: "hour", home_address: "1 Main" }) }]),
    ),
    hr_key_version: vi.fn(async () => okv(3)),
    decide_job_change: vi.fn(async () => okv(null)),
  };
  wrap(<ChangesScreen api={api as never} vault={vault} />);
  expect(await screen.findByText(/to \$22\.50 per hour/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve the change for Linh" }));
  await waitFor(() => expect(api.decide_job_change).toHaveBeenCalled());
  const [id, approve, , sealed] = api.decide_job_change.mock.calls[0] as unknown as [
    bigint,
    boolean,
    string,
    { base_ns: bigint; hr_ciphertext: Uint8Array; self_ciphertext: Uint8Array; history_ciphertext: Uint8Array },
  ];
  expect([id, approve, sealed.base_ns]).toEqual([5n, true, 42n]);
  const read = (u: Uint8Array) => JSON.parse(new TextDecoder().decode(u));
  expect(read(sealed.hr_ciphertext)).toEqual({ id: "hr:1:v3", f: { pay_cents: 2250, pay_per: "hour", home_address: "1 Main" } });
  expect(read(sealed.self_ciphertext).id).toBe("person:7");
  expect(read(sealed.history_ciphertext).f).toEqual({ from: 2000, to: 2250, pay_per: "hour" });
});

test("sending back needs a reason", async () => {
  const api = { waiting_job_changes: vi.fn(async () => okv([change({ has_pay: false, kind: ChangeKindKey.Title, new_title: "Lead tech" })])), decide_job_change: vi.fn(async () => okv(null)) };
  wrap(<ChangesScreen api={api as never} vault={vault} />);
  fireEvent.click(await screen.findByRole("button", { name: "Send back" }));
  const send = screen.getAllByRole("button", { name: "Send back" }).at(-1)!;
  expect(send).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Why"), { target: { value: "Wait for the review" } });
  fireEvent.click(send);
  await waitFor(() => expect(api.decide_job_change).toHaveBeenCalledWith(5n, false, "Wait for the review", null));
});

test("history lists dated events, and Me shows changes without figures", async () => {
  const api = {
    person_history: vi.fn(async () =>
      okv([
        { date: "2027-01-01", kind: HistoryEventKind.PayChange, text: "Pay rate changed", change_id: 5n, by: "Thong" },
        { date: "2026-01-05", kind: HistoryEventKind.Started, text: "Started as Nail tech" },
      ]),
    ),
    person_job_changes: vi.fn(async () => okv([change({ status: ChangeStatus.Applied, can_decide: false, can_cancel: false })])),
  };
  wrap(<PersonHistoryScreen api={api as never} person={person} titles={[]} canRequest={false} vault={vault} />);
  expect(await screen.findByText("Started as Nail tech")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Request a change" })).toBeNull();
  wrap(<MyChangesScreen api={api as never} person={7n} />);
  expect(await screen.findByText("In effect")).toBeInTheDocument();
  expect(screen.queryByText(/\$/)).toBeNull();
});
