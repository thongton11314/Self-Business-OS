// Checklist templates (#591, decision 0075, board 90's "Nail technician
// template"): the onboarding and offboarding items each job title gets, who
// each waits on, when it is due counted from the start date or last day, and
// whether HR reviews it. A title with no template of its own uses the
// company's, and a company with none uses the built-in list. Saving changes
// only hires and last days recorded afterwards; items already made stay.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { HrTemplateItem, HrTemplateView } from "../bindings/organization/organization";
import { ChecklistKind, NodeKindKey } from "../bindings/organization/enums";
import { useT, type MessageKey } from "../i18n";
import { Button, FIELD, Select } from "../ui/controls";
import { StatusChip } from "../ui/StatusChip";

export type TemplateApi = Pick<Api, "hr_template" | "save_hr_template" | "list_nodes" | "list_catalogs">;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";

export const OWNERS: { key: string; label: MessageKey }[] = [
  { key: "new_hire", label: "tpl.owner.newHire" },
  { key: "location_manager", label: "tpl.owner.manager" },
  { key: "hr_manager", label: "tpl.owner.hr" },
  { key: "owner", label: "tpl.owner.owner" },
];

const SOURCE: Record<string, MessageKey> = {
  title: "tpl.source.title",
  company: "tpl.source.company",
  built_in: "tpl.source.builtIn",
};

/** A row being edited: the due offset as typed. */
type Row = Omit<HrTemplateItem, "due_offset_days"> & { due: string };

export function toRows(items: readonly HrTemplateItem[]): Row[] {
  return items.map(({ due_offset_days, ...i }) => ({ ...i, due: due_offset_days === undefined ? "" : String(due_offset_days) }));
}

/** Rows back to items; undefined when a due offset isn't a whole number. */
export function toItems(rows: readonly Row[]): HrTemplateItem[] | undefined {
  const out: HrTemplateItem[] = [];
  for (const { due, ...r } of rows) {
    const d = due.trim();
    if (d && !/^-?\d+$/.test(d)) return undefined;
    out.push({ ...r, item: r.item.trim(), due_offset_days: d ? Number(d) : undefined });
  }
  return out;
}

function Editor({ api, tpl, company, title, kind }: { api: TemplateApi; tpl: HrTemplateView; company: bigint; title: bigint | undefined; kind: ChecklistKind }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [rows, setRows] = useState<Row[]>(() => toRows(tpl.items));
  const [saved, setSaved] = useState(false);
  const leaving = kind === ChecklistKind.Offboarding;
  const save = useMutation({
    mutationFn: async (items: HrTemplateItem[]) => ok(await api.save_hr_template({ company_id: company, job_title_id: title, kind, items })),
    onSuccess: () => setSaved(true),
    onSettled: () => qc.invalidateQueries({ queryKey: ["hr_template"] }),
  });
  const set = (i: number, patch: Partial<Row>) => {
    setSaved(false);
    setRows((rs) => rs.map((r, n) => (n === i ? { ...r, ...patch } : r)));
  };
  const items = toItems(rows);
  const blank = rows.some((r) => !r.item.trim());
  const reason = !items ? t("tpl.badDue") : blank ? t("tpl.blank") : rows.length === 0 ? t("tpl.empty") : undefined;
  const owners = leaving ? OWNERS.filter((o) => o.key !== "new_hire") : OWNERS;
  return (
    <section className={`${card} space-y-3`} aria-label={t("tpl.items")}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="mr-auto font-semibold">{t("tpl.items")}</h2>
        <StatusChip>{t(SOURCE[tpl.source] ?? "tpl.source.builtIn")}</StatusChip>
      </div>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t(leaving ? "tpl.dueHelpLeaving" : "tpl.dueHelp")}</p>
      <ol className="space-y-2">
        {rows.map((r, i) => (
          <li key={i} className="grid gap-2 rounded-md border border-slate-200 p-2 sm:grid-cols-[1fr_12rem_7rem_auto] sm:items-end dark:border-slate-800">
            <label className="flex flex-col gap-1">
              <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("tpl.item", { n: i + 1 })}</span>
              <input className={FIELD} maxLength={120} value={r.item} onChange={(e) => set(i, { item: e.target.value })} />
            </label>
            <Select label={t("tpl.owner")} value={r.owner_role} onChange={(e) => set(i, { owner_role: e.target.value })}>
              {owners.map((o) => (
                <option key={o.key} value={o.key}>
                  {t(o.label)}
                </option>
              ))}
            </Select>
            <label className="flex flex-col gap-1">
              <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("tpl.due")}</span>
              <input className={FIELD} inputMode="numeric" value={r.due} onChange={(e) => set(i, { due: e.target.value })} />
            </label>
            <div className="flex flex-wrap items-center gap-3 text-sm">
              <label className="flex min-h-10 items-center gap-1">
                <input type="checkbox" checked={r.needs_review} onChange={(e) => set(i, { needs_review: e.target.checked })} />
                {t("tpl.review")}
              </label>
              {leaving && (
                <label className="flex min-h-10 items-center gap-1">
                  <input type="checkbox" checked={r.tag === "final_pay"} onChange={(e) => set(i, { tag: e.target.checked ? "final_pay" : undefined })} />
                  {t("tpl.finalPay")}
                </label>
              )}
              <Button
                aria-label={t("tpl.remove", { n: i + 1 })}
                onClick={() => {
                  setSaved(false);
                  setRows((rs) => rs.filter((_, n) => n !== i));
                }}
              >
                {t("tpl.removeShort")}
              </Button>
            </div>
          </li>
        ))}
      </ol>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          disabled={rows.length >= 30}
          onClick={() => {
            setSaved(false);
            setRows((rs) => [...rs, { item: "", owner_role: leaving ? "location_manager" : "new_hire", due: "0", needs_review: false, tag: undefined }]);
          }}
        >
          {t("tpl.add")}
        </Button>
        <span className="flex-1" />
        {tpl.source !== "built_in" && (tpl.source === "title") === (title !== undefined) && (
          <Button disabled={save.isPending} onClick={() => save.mutate([])}>
            {t(title === undefined ? "tpl.useBuiltIn" : "tpl.useCompany")}
          </Button>
        )}
        <Button variant="primary" disabledReason={reason} disabled={save.isPending} onClick={() => items && save.mutate(items)}>
          {t("tpl.save")}
        </Button>
      </div>
      {saved && <p className="text-sm text-teal-800 dark:text-teal-300">{t("tpl.saved")}</p>}
      {save.error && (
        <p role="alert" className="text-sm text-rose-700 dark:text-rose-300">
          {String((save.error as Error).message ?? save.error)}
        </p>
      )}
    </section>
  );
}

export function ChecklistTemplates({ api }: { api: TemplateApi }) {
  const { t } = useT();
  const nodes = useQuery({ queryKey: ["nodes"], queryFn: async () => ok(await api.list_nodes()) });
  const catalogs = useQuery({ queryKey: ["catalogs"], queryFn: async () => ok(await api.list_catalogs()) });
  const companies = (nodes.data ?? []).filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const titles = (catalogs.data?.job_titles ?? []).filter((x) => !x.archived);
  const [company, setCompany] = useState("");
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState<ChecklistKind>(ChecklistKind.Onboarding);
  const companyId = company ? BigInt(company) : companies[0]?.id;
  const titleId = title ? BigInt(title) : undefined;
  const tpl = useQuery({
    queryKey: ["hr_template", String(companyId), title, kind],
    enabled: companyId !== undefined,
    queryFn: async () => ok(await api.hr_template(companyId!, titleId ?? null, kind)),
  });
  return (
    <div className="space-y-4">
      <h1 className="text-2xl font-semibold">{t("tpl.title")}</h1>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("tpl.help")}</p>
      <div className={`${card} grid gap-3 sm:grid-cols-3`}>
        {companies.length > 1 && (
          <Select label={t("tpl.company")} value={String(companyId ?? "")} onChange={(e) => setCompany(e.target.value)}>
            {companies.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </Select>
        )}
        <Select label={t("tpl.jobTitle")} value={title} onChange={(e) => setTitle(e.target.value)}>
          <option value="">{t("tpl.companyDefault")}</option>
          {titles.map((x) => (
            <option key={String(x.id)} value={String(x.id)}>
              {x.name}
            </option>
          ))}
        </Select>
        <Select label={t("tpl.kind")} value={kind} onChange={(e) => setKind(e.target.value as ChecklistKind)}>
          <option value={ChecklistKind.Onboarding}>{t("tpl.kind.joining")}</option>
          <option value={ChecklistKind.Offboarding}>{t("tpl.kind.leaving")}</option>
        </Select>
      </div>
      {tpl.error && (
        <p role="alert" className="text-sm text-rose-700 dark:text-rose-300">
          {String((tpl.error as Error).message ?? tpl.error)}
        </p>
      )}
      {tpl.data && companyId !== undefined && (
        <Editor key={`${companyId}-${title}-${kind}-${tpl.data.updated_at_ns ?? 0n}-${tpl.data.source}`} api={api} tpl={tpl.data} company={companyId} title={titleId} kind={kind} />
      )}
    </div>
  );
}
