// A what-if scenario Ask drafted (#332; mockup board 42): the levers and the
// 36-month figures, marked as not saved. Save stores it under the person's own
// name through save_scenario (scenario.plan, audited); "Open in What-if" carries
// the levers to the What-if tab to keep working. Ask itself never saves.
import { useMutation } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ok, type Api } from "../api/organization";
import type { AskScenarioDraft, LeverView } from "../bindings/organization/organization";
import { button, primary } from "../books/style";
import { getLang, translate, useT } from "../i18n";
import { Facts, KINDS } from "../pages/WhatIf";
import { putScenario } from "./drafts";

/** "Open a location: Third spa, from month 4, loan 8% over 60 months". */
export function leverLine(l: LeverView, kindLabel: string): string {
  const parts: string[] = [];
  const v = Object.values(l)[1] as Record<string, unknown>;
  const name = (v.title ?? v.name) as string | undefined;
  if (name) parts.push(name);
  parts.push(translate(getLang(), "ask.sc.month", { n: String(v.start_month) }));
  const f = v.funding as { loan_cents: bigint; rate_bp: bigint; term_months: number } | undefined;
  if (f && f.loan_cents > 0n) parts.push(translate(getLang(), "ask.sc.loan", { rate: (Number(f.rate_bp) / 100).toString(), months: f.term_months }));
  return `${kindLabel}: ${parts.join(", ")}`;
}

export function ScenarioDraftCard({ d, api }: { d: AskScenarioDraft; api: Pick<Api, "save_scenario"> }) {
  const { t } = useT();
  const navigate = useNavigate();
  const save = useMutation({
    mutationFn: async () => ok(await api.save_scenario(null, d.draft.scope_id, d.draft.name, d.draft.levers)),
  });
  const openInWhatIf = () => {
    putScenario(d.draft);
    void navigate({ to: "/plans", search: { tab: "whatif" } as never });
  };
  return (
    <section aria-label={t("ask.sc.aria", { name: d.draft.name })} className="mt-2 space-y-2 rounded-lg border border-dashed border-teal-400 p-3">
      <div className="flex items-center gap-2">
        <h3 className="font-medium">{d.draft.name}</h3>
        <span className="rounded bg-amber-100 px-2 text-xs text-amber-900 dark:bg-amber-900 dark:text-amber-100">{save.isSuccess ? t("ask.sc.saved") : t("ask.sc.draft")}</span>
      </div>
      <ul className="list-disc pl-5 text-sm">
        {d.draft.levers.map((l, i) => (
          <li key={i}>{leverLine(l, t(KINDS.find(([k]) => k === l.__kind__)![1]))}</li>
        ))}
      </ul>
      <Facts o={d.outcome} />
      <p className="text-xs text-slate-500">{t("ask.sc.hint")}</p>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={primary} disabled={save.isPending || save.isSuccess} onClick={() => save.mutate()}>
          {save.isSuccess ? t("ask.sc.saved") : t("ask.sc.save")}
        </button>
        <button type="button" className={button} onClick={openInWhatIf}>
          {t("ask.sc.open")}
        </button>
      </div>
      {save.isError && (
        <p role="alert" className="text-sm text-red-700">
          {save.error instanceof Error ? save.error.message : String(save.error)}
        </p>
      )}
    </section>
  );
}
