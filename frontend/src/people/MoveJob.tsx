// Move someone to another place (#524; mockup board 63; decision 0069). The
// canister does the work in one call: the old job ends the day before, a linked
// job starts on the first day, and access moves at the new place's local
// midnight. This screen asks for the place and day, shows what will happen
// (preview_move, the same check the save runs), and lists moves on the
// person's page with Cancel until the first day.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { NodeKindKey, type JobTitleView, type JobView, type MovePlanView, type MoveRequest, type MoveView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { longDate, useT, type MessageKey } from "../i18n";

export type MoveApi = Pick<Api, "preview_move" | "move_person" | "cancel_move" | "person_moves">;

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

/** The next Monday after `today` (YYYY-MM-DD), the usual first day. */
export function nextMonday(today: Date = new Date()): string {
  const d = new Date(Date.UTC(today.getFullYear(), today.getMonth(), today.getDate()));
  const add = (8 - d.getUTCDay()) % 7 || 7;
  d.setUTCDate(d.getUTCDate() + add);
  return d.toISOString().slice(0, 10);
}

/** Places a job can move to: open companies and their locations and offices, not where it is now. */
export function movePlaces(nodes: readonly NodeView[], job: Pick<JobView, "company_id" | "location_id">): NodeView[] {
  const here = job.location_id ?? job.company_id;
  return nodes.filter((n) => n.kind !== NodeKindKey.Organization && !n.archived && n.id !== here);
}

/** The company and location a place stands for. */
export function placeParts(n: NodeView): { company_id: bigint; location_id?: bigint } {
  return n.kind === NodeKindKey.LegalEntity || n.legal_entity_id === undefined ? { company_id: n.id } : { company_id: n.legal_entity_id, location_id: n.id };
}

/** "location_manager" → the translation key "role.LocationManager". */
export function roleKey(k: string): MessageKey {
  return `role.${k
    .split("_")
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join("")}` as MessageKey;
}

const nodeName = (nodes: readonly NodeView[], id: bigint) => nodes.find((n) => n.id === id)?.name ?? `#${id}`;

/** A link from Ask fills the form in: ?person=&move=&to=&day= (#524). */
export function moveFromLink(search: string): { person: bigint; job: bigint; to?: bigint; day?: string } | undefined {
  const q = new URLSearchParams(search);
  const num = (k: string) => (/^\d+$/.test(q.get(k) ?? "") ? BigInt(q.get(k)!) : undefined);
  const person = num("person");
  const job = num("move");
  if (person === undefined || job === undefined) return undefined;
  const day = q.get("day") ?? undefined;
  return { person, job, to: num("to"), day: day && /^\d{4}-\d{2}-\d{2}$/.test(day) ? day : undefined };
}

function WhatHappens({ plan, nodes, managers }: { plan: MovePlanView; nodes: readonly NodeView[]; managers: readonly PersonView[] }) {
  const { t } = useT();
  const to = nodeName(nodes, plan.to_place);
  const from = nodeName(nodes, plan.from_place);
  const oldManager = managers.find((p) => p.id === plan.old_manager_id)?.display_name;
  const roles = (keys: string[]) => keys.map((k) => t(roleKey(k))).join(", ");
  return (
    <section aria-label={t("jobMove.whatHappens")} className="space-y-2 rounded-lg border border-slate-200 p-4 text-sm dark:border-slate-800">
      <h3 className="font-semibold">{t("jobMove.whatHappens")}</h3>
      <ul className="list-disc space-y-1 pl-5">
        <li>{t("jobMove.access", { from, to, day: longDate(plan.first_day), last: longDate(plan.last_day) })}</li>
        {plan.access_moving.length > 0 && <li>{t("jobMove.roles", { roles: roles(plan.access_moving) })}</li>}
        {plan.access_left.length > 0 && <li className="text-amber-700 dark:text-amber-400">{t("jobMove.left", { roles: roles(plan.access_left), from })}</li>}
        <li>{oldManager ? t("jobMove.oldManager", { name: oldManager, from }) : t("jobMove.oldPlace", { from })}</li>
        <li>{t("jobMove.timesheets")}</li>
        {plan.shifts_removed > 0 && <li>{t("jobMove.shifts", { count: String(plan.shifts_removed), from })}</li>}
        {plan.claims_waiting > 0 && <li>{t("jobMove.claims", { count: String(plan.claims_waiting) })}</li>}
        <li>{plan.new_employer ? t("jobMove.newEmployer", { to }) : t("jobMove.sameEmployer")}</li>
        <li>{t("jobMove.told")}</li>
      </ul>
    </section>
  );
}

/** The Move button and form on one current job. */
export function JobMove({
  api,
  person,
  job,
  nodes,
  titles,
  managers,
  start,
  onChanged,
}: {
  api: MoveApi;
  person: PersonView;
  job: JobView;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  managers: readonly PersonView[];
  /** Filled in from an Ask link. */
  start?: { to?: bigint; day?: string };
  onChanged: () => Promise<void>;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const [open, setOpen] = useState(start !== undefined);
  const [to, setTo] = useState(start?.to?.toString() ?? "");
  const [day, setDay] = useState(start?.day ?? nextMonday());
  const [title, setTitle] = useState(job.job_title_id?.toString() ?? "");
  const [manager, setManager] = useState("");
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const places = movePlaces(nodes, job);
  const target = places.find((n) => n.id.toString() === to);
  const req: MoveRequest | undefined =
    target && day
      ? {
          job_id: job.id,
          ...placeParts(target),
          first_day: day,
          job_title_id: title ? BigInt(title) : undefined,
          manager_id: manager ? BigInt(manager) : undefined,
          reason: reason.trim() || undefined,
        }
      : undefined;
  const plan = useQuery({
    queryKey: ["preview_move", String(job.id), to, day, title, manager],
    enabled: open && req !== undefined,
    retry: false,
    queryFn: async () => ok(await api.preview_move({ ...req!, reason: undefined })),
  });
  if (!person.can_manage || !job.current || job.end_date !== undefined) return null;
  if (!open) {
    return (
      <button type="button" className={button} onClick={() => setOpen(true)}>
        {t("jobMove.button")}
      </button>
    );
  }
  const save = async () => {
    if (!req) return;
    setBusy(true);
    setError("");
    try {
      ok(await api.move_person(req));
      setOpen(false);
      await qc.invalidateQueries({ queryKey: ["person_moves"] });
      await onChanged();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="mt-3 grid w-full gap-4 lg:grid-cols-2">
      <form
        aria-label={t("jobMove.title")}
        className="grid gap-3 rounded-lg border border-slate-200 p-4 text-sm dark:border-slate-800"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <h3 className="font-semibold">{t("jobMove.title")}</h3>
        <label className="grid gap-1">
          {t("jobMove.newPlace")}
          <select className={input} value={to} onChange={(e) => setTo(e.target.value)} required>
            <option value="">{t("jobMove.pickPlace")}</option>
            {places.map((n) => (
              <option key={n.id.toString()} value={n.id.toString()}>
                {n.kind === NodeKindKey.LegalEntity ? t("jobMove.wholeCompany", { name: n.name }) : `${n.name}, ${nodeName(nodes, n.legal_entity_id ?? n.id)}`}
              </option>
            ))}
          </select>
        </label>
        <div className="grid gap-1">
          <label className="grid gap-1">
            {t("jobMove.firstDay")}
            <input type="date" className={input} value={day} onChange={(e) => setDay(e.target.value)} required aria-describedby={`move-day-${job.id}`} />
          </label>
          <span id={`move-day-${job.id}`} className="text-xs text-slate-500">
            {t("jobMove.firstDayHint")}
          </span>
        </div>
        <label className="grid gap-1">
          {t("people.jobTitle")}
          <select className={input} value={title} onChange={(e) => setTitle(e.target.value)}>
            <option value="">{t("people.noTitle")}</option>
            {titles.map((x) => (
              <option key={String(x.id)} value={String(x.id)}>
                {x.name}
              </option>
            ))}
          </select>
        </label>
        <label className="grid gap-1">
          {t("people.manager")}
          <select className={input} value={manager} onChange={(e) => setManager(e.target.value)}>
            <option value="">{t("people.noManager")}</option>
            {managers.map((p) => (
              <option key={p.id.toString()} value={p.id.toString()}>
                {p.display_name}
              </option>
            ))}
          </select>
        </label>
        <label className="grid gap-1">
          {t("jobMove.reason")}
          <input className={input} value={reason} maxLength={300} onChange={(e) => setReason(e.target.value)} />
        </label>
        <div className="flex flex-wrap gap-2">
          <button type="submit" className={primary} disabled={busy || !req || plan.isError}>
            {t("jobMove.save")}
          </button>
          <button type="button" className={button} onClick={() => setOpen(false)}>
            {t("people.cancel")}
          </button>
        </div>
        {error && (
          <p role="alert" className="text-red-600">
            {error}
          </p>
        )}
      </form>
      {plan.data && <WhatHappens plan={plan.data} nodes={nodes} managers={managers} />}
      {plan.error && (
        <p role="alert" className="text-sm text-red-600">
          {plan.error.message}
        </p>
      )}
    </div>
  );
}

/** Moves on a person's page: a banner for one still to come, with Cancel, and the history. */
export function PersonMoves({ api, person, nodes, onChanged }: { api: MoveApi; person: PersonView; nodes: readonly NodeView[]; onChanged: () => Promise<void> }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [error, setError] = useState("");
  const moves = useQuery({ queryKey: ["person_moves", String(person.id)], queryFn: async () => ok(await api.person_moves(person.id)) });
  const list: MoveView[] = (moves.data ?? []).filter((m) => !m.cancelled);
  if (list.length === 0) return null;
  const cancel = async (id: bigint) => {
    setError("");
    try {
      ok(await api.cancel_move(id));
      await qc.invalidateQueries({ queryKey: ["person_moves", String(person.id)] });
      await onChanged();
    } catch (e) {
      setError((e as Error).message);
    }
  };
  return (
    <div className="space-y-2">
      {list.map((m) =>
        m.can_cancel ? (
          <div key={m.id.toString()} role="status" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-teal-600 bg-teal-50 p-3 text-sm dark:bg-teal-950">
            <span>
              <strong>{t("jobMove.scheduled", { to: nodeName(nodes, m.to_place), day: longDate(m.first_day) })}</strong>
              {m.reason && <span className="block text-slate-600 dark:text-slate-400">{m.reason}</span>}
            </span>
            <button type="button" className={button} onClick={() => void cancel(m.id)}>
              {t("jobMove.cancel")}
            </button>
          </div>
        ) : (
          <p key={m.id.toString()} className="text-sm text-slate-600 dark:text-slate-400">
            {t("jobMove.history", { from: nodeName(nodes, m.from_place), to: nodeName(nodes, m.to_place), day: longDate(m.first_day) })}
          </p>
        ),
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
    </div>
  );
}
