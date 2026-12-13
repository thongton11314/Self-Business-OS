// Hiring, onboarding and offboarding (#77; design doc "Onboarding" and
// "Offboarding", mockup board 11). A manager or HR opens a hire request; HR
// approves within the job title's pay range, the owner otherwise. A new hire who
// signs in before their start date sees only their onboarding. A last day ends
// every grant at local midnight after it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  ChecklistKind,
  HireStatus,
  NodeKindKey,
  PayTypeKey,
  RoleKey,
  type HireApproved,
  type HireRequestInput,
  type HireRequestView,
  type HrChecklists,
  type HrTaskView,
  type JobTitleView,
  type MyOnboardingView,
  type NodeView,
  type PersonView,
} from "../bindings/organization/organization";
import { button, input, primary } from "../books/style";

type HireApi = Pick<Api, "request_hire" | "hire_requests" | "approve_hire" | "reject_hire" | "move_hire_start">;
type HrApi = Pick<Api, "hr_checklists" | "set_hr_task" | "record_last_day">;

export const HIRE_ROLES: [RoleKey, string][] = [
  [RoleKey.Staff, "Staff"],
  [RoleKey.LocationManager, "Location manager"],
  [RoleKey.HrManager, "HR manager"],
  [RoleKey.Accountant, "Accountant"],
  [RoleKey.FinanceController, "Finance controller"],
];

const STATUS: Record<HireStatus, string> = {
  [HireStatus.Submitted]: "Waiting for approval",
  [HireStatus.Approved]: "Approved",
  [HireStatus.Rejected]: "Turned down",
  [HireStatus.Cancelled]: "Cancelled",
};

/** Who approves, in words. */
export function approverText(h: Pick<HireRequestView, "needs_owner" | "status">): string {
  if (h.status !== HireStatus.Submitted) return STATUS[h.status];
  return h.needs_owner ? "Waiting for the owner (pay outside the title's range)" : "Waiting for HR";
}

/** Dollars typed as "18.50" to cents; undefined when it isn't an amount. */
export function payCents(text: string): bigint | undefined {
  const t = text.trim().replace(/[$,]/g, "");
  if (!/^\d+(\.\d{1,2})?$/.test(t)) return undefined;
  const [whole, frac = ""] = t.split(".");
  const c = BigInt(whole) * 100n + BigInt((frac + "00").slice(0, 2));
  return c > 0n ? c : undefined;
}

const err = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function HiringPanel({ nodes, titles }: { nodes: readonly NodeView[]; titles: readonly JobTitleView[] }) {
  const { api, principal } = useAuth();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [company, setCompany] = useState(companies[0]?.id);
  if (!api || company === undefined) return null;
  return (
    <HiringScreen
      api={api}
      principal={String(principal ?? "")}
      company={company}
      companies={companies}
      setCompany={setCompany}
      nodes={nodes}
      titles={titles}
    />
  );
}

export function HiringScreen({
  api,
  principal,
  company,
  companies,
  setCompany,
  nodes,
  titles,
}: {
  api: HireApi;
  principal: string;
  company: bigint;
  companies: readonly NodeView[];
  setCompany: (c: bigint) => void;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
}) {
  const qc = useQueryClient();
  const key = ["hire_requests", principal, String(company)];
  const list = useQuery({ queryKey: key, queryFn: async () => ok(await api.hire_requests(company)), retry: false });
  const [asking, setAsking] = useState(false);
  const [issued, setIssued] = useState<HireApproved>();
  const refresh = () => qc.invalidateQueries({ queryKey: key });
  if (list.isError) return null; // No people access at this company.
  const requests = list.data ?? [];
  return (
    <section aria-label="Hiring" className="space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="mr-auto text-lg font-semibold">Hiring</h2>
        {companies.length > 1 && (
          <select aria-label="Company" className={input} value={String(company)} onChange={(e) => setCompany(BigInt(e.target.value))}>
            {companies.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
        )}
        {!asking && (
          <button type="button" className={primary} onClick={() => setAsking(true)}>
            Request a hire
          </button>
        )}
      </div>
      {asking && (
        <HireForm
          company={company}
          nodes={nodes}
          titles={titles}
          onSave={async (h) => {
            ok(await api.request_hire(h));
            setAsking(false);
            await refresh();
          }}
          cancel={() => setAsking(false)}
        />
      )}
      {issued && (
        <p role="status" className="rounded-md bg-teal-50 px-3 py-2 text-sm dark:bg-teal-950">
          Approved. {issued.invite.emailed ? "The invite was emailed." : "Share this invite link now; it isn't shown again: "}
          {!issued.invite.emailed && issued.invite.link && <code className="break-all">{issued.invite.link}</code>} Access starts{" "}
          {new Date(Number(issued.starts_at_ns / 1_000_000n)).toLocaleString()}.
        </p>
      )}
      {requests.length === 0 ? (
        <p className="text-sm text-slate-500">No hire requests yet.</p>
      ) : (
        <ul className="space-y-2">
          {requests.map((h) => (
            <HireRow
              key={String(h.id)}
              h={h}
              nodes={nodes}
              titles={titles}
              mine={h.requested_by.toText() === principal}
              approve={async () => {
                setIssued(ok(await api.approve_hire(h.id, window.location.origin)));
                await refresh();
              }}
              reject={async (note) => {
                ok(await api.reject_hire(h.id, note));
                await refresh();
              }}
              move={async (d) => {
                ok(await api.move_hire_start(h.id, d));
                await refresh();
              }}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

function HireRow({
  h,
  nodes,
  titles,
  mine,
  approve,
  reject,
  move,
}: {
  h: HireRequestView;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  mine: boolean;
  approve: () => Promise<void>;
  reject: (note: string) => Promise<void>;
  move: (date: string) => Promise<void>;
}) {
  const [note, setNote] = useState("");
  const [date, setDate] = useState(h.start_date);
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const run = async (f: () => Promise<void>) => {
    setError(undefined);
    setBusy(true);
    try {
      await f();
    } catch (e) {
      setError(err(e));
    } finally {
      setBusy(false);
    }
  };
  const place = nodes.find((n) => n.id === (h.location_id ?? h.company_id))?.name ?? "";
  const title = titles.find((t) => t.id === h.job_title_id)?.name;
  const role = HIRE_ROLES.find(([r]) => r === h.role)?.[1] ?? "";
  return (
    <li className="rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800" aria-label={`Hire ${h.display_name}`}>
      <p className="font-medium">
        {h.display_name} · {title ?? role} at {place} · starts {h.start_date}
      </p>
      <p className="text-slate-600 dark:text-slate-400">
        {approverText(h)}
        {h.note ? `: ${h.note}` : ""}
      </p>
      {h.status === HireStatus.Submitted && !mine && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <button type="button" className={primary} disabled={busy} onClick={() => run(approve)}>
            Approve and send the invite
          </button>
          <input aria-label="Reason to turn down" className={input} value={note} placeholder="Reason, to turn it down" onChange={(e) => setNote(e.target.value)} />
          <button type="button" className={button} disabled={busy || !note.trim()} onClick={() => run(() => reject(note))}>
            Turn down
          </button>
        </div>
      )}
      {h.status === HireStatus.Approved && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-2">
            Start date
            <input type="date" className={input} value={date} onChange={(e) => setDate(e.target.value)} />
          </label>
          <button type="button" className={button} disabled={busy || date === h.start_date} onClick={() => run(() => move(date))}>
            Move start date
          </button>
        </div>
      )}
      {error && (
        <p role="alert" className="mt-1 text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </li>
  );
}

export function HireForm({
  company,
  nodes,
  titles,
  onSave,
  cancel,
}: {
  company: bigint;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  onSave: (h: HireRequestInput) => Promise<void>;
  cancel: () => void;
}) {
  const places = nodes.filter((n) => n.legal_entity_id === company && n.kind !== NodeKindKey.LegalEntity && !n.archived);
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [place, setPlace] = useState(places[0] ? String(places[0].id) : "");
  const [title, setTitle] = useState("");
  const [role, setRole] = useState<RoleKey>(RoleKey.Staff);
  const [payType, setPayType] = useState<PayTypeKey>(PayTypeKey.Hourly);
  const [pay, setPay] = useState("");
  const [start, setStart] = useState("");
  const [error, setError] = useState<string>();
  const t = titles.find((x) => String(x.id) === title);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const cents = payCents(pay);
    if (cents === undefined) return setError("Enter the pay in dollars, like 18.50.");
    setError(undefined);
    try {
      await onSave({
        company_id: company,
        location_id: place ? BigInt(place) : undefined,
        person_id: undefined,
        display_name: name.trim(),
        email: email.trim() || undefined,
        job_title_id: t?.id ?? undefined,
        role,
        pay_type: payType,
        pay_cents: cents,
        start_date: start,
      });
    } catch (e) {
      setError(err(e));
    }
  };
  return (
    <form aria-label="Hire request" onSubmit={submit} className="grid gap-3 sm:grid-cols-2">
      <label className="text-sm">
        Name
        <input className={input} required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="text-sm">
        Email for the invite (optional)
        <input className={input} type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
      </label>
      <label className="text-sm">
        Where
        <select className={input} value={place} onChange={(e) => setPlace(e.target.value)}>
          <option value="">The company as a whole</option>
          {places.map((p) => (
            <option key={String(p.id)} value={String(p.id)}>
              {p.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Job title
        <select
          className={input}
          value={title}
          onChange={(e) => {
            setTitle(e.target.value);
            const picked = titles.find((x) => String(x.id) === e.target.value);
            if (picked) {
              setPayType(picked.pay_type);
              if (HIRE_ROLES.some(([r]) => r === picked.default_role)) setRole(picked.default_role);
            }
          }}
        >
          <option value="">No title</option>
          {titles.map((x) => (
            <option key={String(x.id)} value={String(x.id)}>
              {x.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        App role
        <select className={input} value={role} onChange={(e) => setRole(e.target.value as RoleKey)}>
          {HIRE_ROLES.map(([r, label]) => (
            <option key={r} value={r}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Start date
        <input className={input} type="date" required value={start} onChange={(e) => setStart(e.target.value)} />
      </label>
      <label className="text-sm">
        Pay ({payType === PayTypeKey.Hourly ? "per hour" : "per year"}, USD)
        <input className={input} inputMode="decimal" required value={pay} onChange={(e) => setPay(e.target.value)} />
      </label>
      <label className="text-sm">
        Pay type
        <select className={input} value={payType} onChange={(e) => setPayType(e.target.value as PayTypeKey)}>
          <option value={PayTypeKey.Hourly}>Hourly</option>
          <option value={PayTypeKey.Salary}>Salary</option>
        </select>
      </label>
      <p className="text-xs text-slate-500 sm:col-span-2">
        {t?.pay_min_cents !== undefined && t?.pay_max_cents !== undefined
          ? `Within ${t.name}'s range ($${(Number(t.pay_min_cents) / 100).toFixed(2)} to $${(Number(t.pay_max_cents) / 100).toFixed(2)}) HR approves; above or below it, the owner does.`
          : "Without a title's pay range, the owner approves."}{" "}
        The pay is checked, not stored: give it to payroll directly.
      </p>
      <div className="flex gap-2 sm:col-span-2">
        <button type="submit" className={primary}>
          Send for approval
        </button>
        <button type="button" className={button} onClick={cancel}>
          Cancel
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400 sm:col-span-2">
          {error}
        </p>
      )}
    </form>
  );
}

function TaskList({ tasks, onTick, canTick }: { tasks: readonly HrTaskView[]; onTick: (t: HrTaskView, done: boolean) => void; canTick: (t: HrTaskView) => boolean }) {
  return (
    <ul className="space-y-1 text-sm">
      {tasks.map((t) => (
        <li key={String(t.id)}>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={t.done} disabled={!canTick(t)} onChange={(e) => onTick(t, e.target.checked)} />
            {t.item}
            {t.by_new_hire && <span className="text-xs text-slate-500">(the new hire)</span>}
          </label>
        </li>
      ))}
    </ul>
  );
}

/** A person's checklists and last day, on their page. */
export function PersonHr({ person }: { person: PersonView }) {
  const { api, principal } = useAuth();
  if (!api) return null;
  return <PersonHrScreen api={api} principal={String(principal ?? "")} person={person} />;
}

export function PersonHrScreen({ api, principal, person }: { api: HrApi; principal: string; person: Pick<PersonView, "id" | "display_name"> }) {
  const qc = useQueryClient();
  const key = ["hr_checklists", principal, String(person.id)];
  const lists = useQuery({ queryKey: key, queryFn: async () => ok(await api.hr_checklists(person.id)), retry: false });
  const tick = useMutation({
    mutationFn: async ({ t, done }: { t: HrTaskView; done: boolean }) => ok(await api.set_hr_task(t.id, done)),
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  const [day, setDay] = useState("");
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string>();
  if (!lists.data) return null;
  const data: HrChecklists = lists.data;
  const on = data.tasks.filter((t) => t.kind === ChecklistKind.Onboarding);
  const off = data.tasks.filter((t) => t.kind === ChecklistKind.Offboarding);
  const record = async (e: FormEvent) => {
    e.preventDefault();
    setError(undefined);
    try {
      ok(await api.record_last_day({ person_id: person.id, last_day: day, reason }));
      await qc.invalidateQueries({ queryKey: key });
    } catch (x) {
      setError(err(x));
    }
  };
  return (
    <section aria-label="Onboarding and offboarding" className="space-y-3">
      {on.length > 0 && (
        <div>
          <h3 className="font-medium">Onboarding</h3>
          <TaskList tasks={on} canTick={() => true} onTick={(t, done) => tick.mutate({ t, done })} />
        </div>
      )}
      {data.last_day ? (
        <div>
          <h3 className="font-medium">Last day {data.last_day.last_day}</h3>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {data.last_day.reason}. Access ends {new Date(Number(data.last_day.access_ends_ns / 1_000_000n)).toLocaleString()}. The record stays, read-only.
          </p>
          <TaskList tasks={off} canTick={() => true} onTick={(t, done) => tick.mutate({ t, done })} />
        </div>
      ) : (
        <form aria-label="Record last day" onSubmit={record} className="flex flex-wrap items-end gap-2 text-sm">
          <label>
            Last day
            <input type="date" required className={input} value={day} onChange={(e) => setDay(e.target.value)} />
          </label>
          <label className="flex-1">
            Reason
            <input required maxLength={300} className={input} value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
          <button type="submit" className={button}>
            Record last day
          </button>
          <p className="w-full text-xs text-slate-500">Every access {person.display_name} has ends at midnight after the last day, local time.</p>
        </form>
      )}
      {(error || tick.error) && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error ?? err(tick.error)}
        </p>
      )}
    </section>
  );
}

/** What a new hire sees before their start date (and until their items are done). */
export function OnboardingScreen({ data, onTick, busy }: { data: MyOnboardingView; onTick: (t: HrTaskView, done: boolean) => void; busy?: boolean }) {
  const starts = new Date(Number(data.starts_at_ns / 1_000_000n));
  const mine = data.tasks.filter((t) => t.by_new_hire);
  const others = data.tasks.filter((t) => !t.by_new_hire);
  return (
    <main className="mx-auto max-w-xl space-y-4 p-6">
      <h1 className="text-2xl font-semibold">Welcome, {data.display_name}</h1>
      <p>
        You start at {data.place} on {data.start_date}. The rest of the app opens {starts.toLocaleString()}. Until then, here's what to get ready.
      </p>
      <section>
        <h2 className="font-medium">For you</h2>
        <TaskList tasks={mine} canTick={() => !busy} onTick={onTick} />
        <p className="mt-1 text-xs text-slate-500">Add your personal details on the Me page once it opens, or tick these when HR has them.</p>
      </section>
      {others.length > 0 && (
        <section>
          <h2 className="font-medium">Your manager is getting ready</h2>
          <TaskList tasks={others} canTick={() => false} onTick={() => {}} />
        </section>
      )}
    </main>
  );
}

/** Shown instead of "no access" to someone whose access starts later. */
export function OnboardingGate({ fallback }: { fallback: React.ReactNode }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["my_onboarding", String(principal ?? "")];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_onboarding()), retry: false });
  const tick = useMutation({
    mutationFn: async ({ t, done }: { t: HrTaskView; done: boolean }) => ok(await api!.set_hr_task(t.id, done)),
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  if (q.isPending) return null;
  if (!q.data) return <>{fallback}</>;
  return <OnboardingScreen data={q.data} busy={tick.isPending} onTick={(t, done) => tick.mutate({ t, done })} />;
}
