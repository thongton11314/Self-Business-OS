// Admin › Integrations: the Ask Business OS card (#105). Admins turn Ask on or off,
// set questions per person per day and the roles it is off for; only an owner
// sets the monthly spend limit and the model. Spend is estimated at list price.
import { RoleKey } from "../bindings/organization/organization";
import { ROLE_LABEL } from "../nav/roles";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok, type Api } from "../api/organization";
import type { AssistantOverview, AssistantSettings } from "../bindings/organization/organization";
import { getLang, translate, translateCount, useT, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);

/** The canister's role names, each shown in the current language. */
export const ROLE_NAMES: Record<string, RoleKey> = {
  owner: RoleKey.Owner,
  admin: RoleKey.Admin,
  finance_controller: RoleKey.FinanceController,
  accountant: RoleKey.Accountant,
  hr_manager: RoleKey.HrManager,
  location_manager: RoleKey.LocationManager,
  staff: RoleKey.Staff,
  cpa: RoleKey.Cpa,
};

/** $12.34 from millionths of a dollar. */
export function dollarsFromMicros(micros: bigint): string {
  return `$${(Number(micros) / 1_000_000).toFixed(2)}`;
}

/** Plain usage line: "This month (2026-12): 14 questions, about $0.42 of $20.00." */
export function usageText(o: AssistantOverview): string {
  if (o.settings.monthly_cap_cents === 0n) return tr("ask.paused");
  const cap = `$${(Number(o.settings.monthly_cap_cents) / 100).toFixed(2)}`;
  const q = translateCount(getLang(), "ask.questions", o.questions);
  return tr("ask.usage", { month: o.month, questions: q, spent: dollarsFromMicros(o.spent_micros), cap });
}

export function AskSettingsCard({ api, principal }: { api: Pick<Api, "assistant_overview" | "set_assistant_settings">; principal: string }) {
  const qc = useQueryClient();
  const key = ["assistant-overview", principal];
  const page = useQuery({ queryKey: key, queryFn: async () => ok(await api.assistant_overview()) });
  const save = useMutation({
    mutationFn: async (s: AssistantSettings) => ok(await api.set_assistant_settings(s)),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
  });
  // Callers without integrations access get an error: the card isn't shown.
  if (page.isPending || page.isError) return null;
  return <AskSettingsForm overview={page.data} saving={save.isPending} error={save.error?.message} onSave={(s) => save.mutate(s)} />;
}

export function AskSettingsForm({ overview, saving, error, onSave }: { overview: AssistantOverview; saving: boolean; error?: string; onSave: (s: AssistantSettings) => void }) {
  const { t } = useT();
  const s = overview.settings;
  const [enabled, setEnabled] = useState(s.enabled);
  const [daily, setDaily] = useState(String(s.daily_limit));
  const [cap, setCap] = useState((Number(s.monthly_cap_cents) / 100).toFixed(2));
  const [model, setModel] = useState(s.model);
  const [off, setOff] = useState<string[]>(s.roles_off);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSave({
      enabled,
      daily_limit: Math.round(Number(daily)),
      monthly_cap_cents: overview.can_set_cap ? BigInt(Math.round(Number(cap) * 100)) : s.monthly_cap_cents,
      model: overview.can_set_cap ? model : s.model,
      roles_off: off,
    });
  };
  const toggle = (r: string) => setOff((o) => (o.includes(r) ? o.filter((x) => x !== r) : [...o, r]));
  const field = "mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 disabled:opacity-60 dark:border-slate-700 dark:bg-slate-900";
  const price = (c: bigint) => `$${(Number(c) / 100).toFixed(2)}`;
  return (
    <article className="mt-6 rounded-lg border border-slate-200 p-4 dark:border-slate-800" aria-label={t("ask.askBusinessOs")}>
      <h2 className="font-medium">{t("ask.askBusinessOs")}</h2>
      <p className="mt-1 text-sm" data-testid="ask-usage">
        {overview.connected ? usageText(overview) : t("ask.connect")}
      </p>
      {overview.connected && (overview.thumbs_up > 0 || overview.thumbs_down > 0) && (
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400" data-testid="ask-thumbs">
          {t("ask.thumbsUsage", { up: overview.thumbs_up, down: overview.thumbs_down })}
        </p>
      )}
      <form onSubmit={submit} className="mt-3 space-y-3 text-sm">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
          {t("ask.askIsOn")}
        </label>
        <label className="block">
          {t("ask.questionsPerPersonPer")}
          <input type="number" min={1} max={500} required value={daily} onChange={(e) => setDaily(e.target.value)} className={field} />
        </label>
        <label className="block">
          {t("ask.monthlySpendLimitUs")}
          <input type="number" min={0} max={10000} step="0.01" required disabled={!overview.can_set_cap} value={cap} onChange={(e) => setCap(e.target.value)} className={field} />
        </label>
        <label className="block">
          {t("ask.model")}
          <select disabled={!overview.can_set_cap} value={model} onChange={(e) => setModel(e.target.value)} className={field}>
            {overview.models.map((m) => (
              <option key={m.id} value={m.id}>
                {t("ask.modelPrice", { name: m.name, input: price(m.input_cents_per_million), output: price(m.output_cents_per_million) })}
              </option>
            ))}
          </select>
        </label>
        {!overview.can_set_cap && <p className="text-xs text-slate-500">{t("ask.onlyAnOwnerChanges")}</p>}
        <fieldset>
          <legend>{t("ask.turnedOffFor")}</legend>
          <div className="mt-1 flex flex-wrap gap-3">
            {Object.entries(ROLE_NAMES).map(([k, role]) => (
              <label key={k} className="flex items-center gap-1">
                <input type="checkbox" checked={off.includes(k)} onChange={() => toggle(k)} />
                {ROLE_LABEL[role]}
              </label>
            ))}
          </div>
        </fieldset>
        <button type="submit" disabled={saving} className="rounded-md bg-slate-900 px-3 py-1.5 text-white dark:bg-slate-100 dark:text-slate-900">
          {saving ? t("cash.saving") : t("ask.save")}
        </button>
        {error && (
          <p role="alert" className="text-red-700 dark:text-red-400">
            {error}
          </p>
        )}
      </form>
    </article>
  );
}
