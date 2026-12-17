// People › Training › Announcements (#628; decision 0081; mockup board 114).
// Short news for staff with the same audience as training programs: companies,
// places and job titles (none picked means all). Sending emails and notifies
// each person once and shows it on their Today until a date; senders see how
// many tapped "I've read it" and may remind the rest once a day. The canister
// decides who may reach whom: the owner and Global Admin anywhere, HR in their
// companies, a manager their own places.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { AnnouncementDraft, AnnouncementView, AudienceView, JobTitleView, NodeView } from "../bindings/organization/organization";
import { NodeKindKey } from "../bindings/organization/enums";
import { useAuth } from "../auth/auth";
import { useNodes } from "../shell/data";
import { shortDate, useT } from "../i18n";
import { button, input, primary } from "../books/style";

export type AnnouncementApi = Pick<Api, "announcements" | "announcement_reach" | "save_announcement" | "send_announcement" | "remind_announcement" | "delete_announcement">;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const DAY_MS = 86_400_000;

function isoDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** A new draft: everyone, ask to read, notify, shows for two weeks. */
export function blankDraft(nowMs: number): AnnouncementDraft {
  return {
    title: "",
    body: "",
    ask_read: true,
    notify: true,
    show_until: isoDay(nowMs + 14 * DAY_MS),
    audience: { companies: new BigUint64Array(), places: new BigUint64Array(), job_titles: new BigUint64Array() },
  };
}

export function draftOf(a: AnnouncementView): AnnouncementDraft {
  return { id: a.id, title: a.title, body: a.body, ask_read: a.ask_read, notify: a.notify, show_until: a.show_until, audience: a.audience };
}

export function toggle(list: BigUint64Array, id: bigint): BigUint64Array {
  return list.includes(id) ? list.filter((x) => x !== id) : BigUint64Array.from([...list, id]);
}

function Picks({ legend, items, picked, onChange }: { legend: string; items: readonly { id: bigint; name: string }[]; picked: BigUint64Array; onChange: (ids: BigUint64Array) => void }) {
  if (items.length === 0) return null;
  return (
    <fieldset className="space-y-1">
      <legend className="text-sm font-medium">{legend}</legend>
      <div className="flex flex-wrap gap-x-4 gap-y-1">
        {items.map((i) => (
          <label key={String(i.id)} className="flex min-h-11 items-center gap-2 text-sm">
            <input type="checkbox" checked={picked.includes(i.id)} onChange={() => onChange(toggle(picked, i.id))} />
            {i.name}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function AnnouncementForm({
  api,
  nodes,
  titles,
  initial,
  sent = false,
  onDone,
}: {
  api: AnnouncementApi;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  initial: AnnouncementDraft;
  /** Already sent: saving changes the text only, with no new notifications. */
  sent?: boolean;
  onDone: () => void;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const [d, setD] = useState<AnnouncementDraft>(initial);
  const [error, setError] = useState("");
  const setAud = (a: Partial<AudienceView>) => setD({ ...d, audience: { ...d.audience, ...a } });
  const reach = useQuery({
    queryKey: ["announcement_reach", d.audience.companies.join(), d.audience.places.join(), d.audience.job_titles.join()],
    queryFn: async () => ok(await api.announcement_reach(d.audience)),
    retry: false,
  });
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const places = nodes.filter((n) => n.kind === NodeKindKey.Location && !n.archived);
  const save = useMutation({
    mutationFn: async (send: boolean) => {
      const id = ok(await api.save_announcement(d));
      if (send) ok(await api.send_announcement(id));
    },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["announcements"] });
      onDone();
    },
    onError: (e: Error) => setError(e.message),
  });
  return (
    <form
      className={`${card} space-y-3`}
      aria-label={t("ann.formTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        setError("");
        save.mutate(false);
      }}
    >
      <h2 className="font-semibold">{initial.id === undefined ? t("ann.new") : t("ann.edit")}</h2>
      {sent && <p className="text-sm text-slate-600 dark:text-slate-400">{t("ann.editSentNote")}</p>}
      <label className="block space-y-1 text-sm">
        <span className="font-medium">{t("ann.title")}</span>
        <input className={`${input} w-full`} value={d.title} maxLength={120} onChange={(e) => setD({ ...d, title: e.target.value })} />
      </label>
      <label className="block space-y-1 text-sm">
        <span className="font-medium">{t("ann.message")}</span>
        <textarea className={`${input} h-24 w-full`} value={d.body} maxLength={2000} onChange={(e) => setD({ ...d, body: e.target.value })} />
      </label>
      <Picks legend={t("ann.companies")} items={companies} picked={d.audience.companies} onChange={(ids) => setAud({ companies: ids })} />
      <Picks legend={t("ann.places")} items={places} picked={d.audience.places} onChange={(ids) => setAud({ places: ids })} />
      <Picks
        legend={t("ann.titles")}
        items={titles.filter((x) => !x.archived && x.id !== undefined).map((x) => ({ id: x.id!, name: x.name }))}
        picked={d.audience.job_titles}
        onChange={(ids) => setAud({ job_titles: ids })}
      />
      <p className="text-sm text-slate-600 dark:text-slate-400">
        {reach.data !== undefined ? t("ann.reach", { n: reach.data }) : reach.error ? reach.error.message : t("ann.reachNone")} {t("ann.noneMeansAll")}
      </p>
      <label className="flex min-h-11 items-center gap-2 text-sm">
        <input type="checkbox" checked={d.ask_read} onChange={(e) => setD({ ...d, ask_read: e.target.checked })} />
        {t("ann.askRead")}
      </label>
      <label className="flex min-h-11 items-center gap-2 text-sm">
        <input type="checkbox" checked={d.notify} onChange={(e) => setD({ ...d, notify: e.target.checked })} />
        {t("ann.notify")}
      </label>
      <label className="block space-y-1 text-sm">
        <span className="font-medium">{t("ann.showUntil")}</span>
        <input type="date" className={input} value={d.show_until} onChange={(e) => setD({ ...d, show_until: e.target.value })} />
      </label>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <button type="button" className={button} onClick={onDone}>
          {t("ann.cancel")}
        </button>
        <button type="submit" className={button} disabled={save.isPending}>
          {sent ? t("ann.save") : t("ann.saveDraft")}
        </button>
        {!sent ? (
          <button
            type="button"
            className={primary}
            disabled={save.isPending || !reach.data}
            onClick={() => {
              setError("");
              save.mutate(true);
            }}
          >
            {t("ann.sendTo", { n: reach.data ?? 0 })}
          </button>
        ) : null}
      </div>
    </form>
  );
}

function Row({ a, api, onEdit }: { a: AnnouncementView; api: AnnouncementApi; onEdit: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [note, setNote] = useState("");
  const act = useMutation({
    mutationFn: async (what: "send" | "remind" | "delete") => {
      if (what === "send") return t("ann.sentTo", { n: ok(await api.send_announcement(a.id)) });
      if (what === "remind") return t("ann.reminded", { n: ok(await api.remind_announcement(a.id)) });
      ok(await api.delete_announcement(a.id));
      return "";
    },
    onSuccess: (msg) => {
      setNote(msg);
      void qc.invalidateQueries({ queryKey: ["announcements"] });
    },
    onError: (e: Error) => setNote(e.message),
  });
  const unread = a.audience_count - a.read_count;
  return (
    <tr className="border-t border-slate-200 align-top dark:border-slate-800">
      <th scope="row" className="py-2 pr-3 text-left font-semibold">
        {a.title}
        {!a.sent && <span className="ml-2 rounded-full bg-slate-100 px-2 py-0.5 text-xs font-semibold text-slate-700 dark:bg-slate-800 dark:text-slate-300">{t("ann.draft")}</span>}
        {note && (
          <p role="status" className="text-xs font-normal text-slate-600 dark:text-slate-400">
            {note}
          </p>
        )}
      </th>
      <td className="py-2 pr-3">{a.audience_label}</td>
      <td className="py-2 pr-3">{a.sent_at_ns !== undefined ? shortDate(isoDay(Number(a.sent_at_ns / 1_000_000n))) : "—"}</td>
      <td className="py-2 pr-3">{a.sent && a.ask_read ? t("ann.readOf", { read: a.read_count, total: a.audience_count }) : a.sent ? t("ann.reachedN", { n: a.audience_count }) : "—"}</td>
      <td className="py-2 pr-3">{shortDate(a.show_until)}</td>
      <td className="py-2">
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={button} onClick={onEdit}>
            {t("ann.editShort")}
          </button>
          {!a.sent && (
            <>
              <button type="button" className={primary} disabled={act.isPending} onClick={() => act.mutate("send")}>
                {t("ann.send")}
              </button>
              <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate("delete")}>
                {t("ann.delete")}
              </button>
            </>
          )}
          {a.can_remind && (
            <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate("remind")}>
              {t("ann.remind", { n: unread })}
            </button>
          )}
        </div>
      </td>
    </tr>
  );
}

export function AnnouncementsScreen({
  api,
  nodes,
  titles,
  nowMs,
  principal,
}: {
  api: AnnouncementApi;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  nowMs: number;
  principal?: string;
}) {
  const { t } = useT();
  const list = useQuery({ queryKey: ["announcements", principal], queryFn: async () => ok(await api.announcements()) });
  const [editing, setEditing] = useState<{ draft: AnnouncementDraft; sent: boolean } | null>(null);
  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("ann.crumb")}</p>
          <h1 className="text-2xl font-semibold">{t("menu.sub.training")}</h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("ann.sub")}</p>
        </div>
        {!editing && (
          <button type="button" className={primary} onClick={() => setEditing({ draft: blankDraft(nowMs), sent: false })}>
            {t("ann.new")}
          </button>
        )}
      </header>
      <h2 className="text-lg font-semibold">{t("ann.heading")}</h2>
      {editing && <AnnouncementForm key={String(editing.draft.id ?? "new")} api={api} nodes={nodes} titles={titles} initial={editing.draft} sent={editing.sent} onDone={() => setEditing(null)} />}
      {list.isLoading && <p>{t("ann.loading")}</p>}
      {list.error && <p role="alert">{list.error.message}</p>}
      {list.data && list.data.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("ann.empty")}</p>}
      {list.data && list.data.length > 0 && (
        <div className={`${card} overflow-x-auto p-0`}>
          <table className="w-full text-sm">
            <thead>
              <tr className="text-left text-xs text-slate-500">
                <th scope="col" className="px-0 py-2 pr-3" style={{ width: "26%" }}>
                  {t("ann.colTitle")}
                </th>
                <th scope="col" className="py-2 pr-3" style={{ width: "26%" }}>
                  {t("ann.colWho")}
                </th>
                <th scope="col" className="py-2 pr-3" style={{ width: "10%" }}>
                  {t("ann.colSent")}
                </th>
                <th scope="col" className="py-2 pr-3" style={{ width: "12%" }}>
                  {t("ann.colRead")}
                </th>
                <th scope="col" className="py-2 pr-3" style={{ width: "10%" }}>
                  {t("ann.colUntil")}
                </th>
                <th scope="col" className="py-2" style={{ width: "16%" }}>
                  <span className="sr-only">{t("ann.colActions")}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {list.data.map((a) => (
                <Row key={String(a.id)} a={a} api={api} onEdit={() => setEditing({ draft: draftOf(a), sent: a.sent })} />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

export function TrainingPage() {
  const { api, principal } = useAuth();
  const nodes = useNodes(true);
  const [nowMs] = useState(() => Date.now());
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_catalogs()) });
  if (!api) return null;
  return <AnnouncementsScreen api={api} nodes={nodes.data ?? []} titles={catalogs.data?.job_titles ?? []} nowMs={nowMs} principal={principal} />;
}
