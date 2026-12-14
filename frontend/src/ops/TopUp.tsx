// Automatic cycle top-up (#331; board 41, decision 0039). The owner funds this
// app's own ICP account from their wallet; when days left fall below their
// threshold, the app turns up to their per-top-up amount into cycles for
// itself, never past their monthly limit. Off until the owner turns it on; a
// change needs a fresh authenticator code (the canister checks every rule).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok, type Api } from "../api/organization";
import { TopUpEventKind, type TopUpSettings, type TopUpView } from "../bindings/organization/organization";
import { useT, type MessageKey } from "../i18n";
import { trillions } from "./OperationsPage";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const input = "mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const E8S = 100_000_000n;

/** "0.50 ICP" from e8s. */
export function icp(e8s: bigint): string {
  const hundredths = (e8s * 100n) / E8S;
  return `${hundredths / 100n}.${String(hundredths % 100n).padStart(2, "0")} ICP`;
}

/** "0.5" or "1.25" to e8s; undefined when it isn't a number with up to 8 decimals. */
export function parseIcp(text: string): bigint | undefined {
  const m = /^\s*(\d+)(?:\.(\d{1,8}))?\s*$/.exec(text);
  if (!m) return undefined;
  return BigInt(m[1]) * E8S + BigInt((m[2] ?? "").padEnd(8, "0"));
}

const KIND: Record<TopUpEventKind, MessageKey> = {
  [TopUpEventKind.Done]: "topup.kind.done",
  [TopUpEventKind.Pending]: "topup.kind.pending",
  [TopUpEventKind.Skip]: "topup.kind.skip",
  [TopUpEventKind.Fail]: "topup.kind.fail",
};

export function TopUpCard({ api }: { api: Pick<Api, "cycle_topup" | "save_cycle_topup"> }) {
  const q = useQuery({ queryKey: ["cycle_topup"], queryFn: async () => ok(await api.cycle_topup()), retry: false });
  if (!q.data) return null;
  return <TopUpForm api={api} view={q.data} />;
}

export function TopUpForm({ api, view }: { api: Pick<Api, "save_cycle_topup">; view: TopUpView }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [enabled, setEnabled] = useState(view.settings.enabled);
  const [days, setDays] = useState(String(view.settings.threshold_days));
  const [amount, setAmount] = useState(icp(view.settings.amount_e8s).replace(" ICP", ""));
  const [limit, setLimit] = useState(icp(view.settings.monthly_limit_e8s).replace(" ICP", ""));
  const [bad, setBad] = useState<string>();
  const save = useMutation({
    mutationFn: async (s: TopUpSettings) => ok(await api.save_cycle_topup(s)),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["cycle_topup"] }),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const a = parseIcp(amount);
    const m = parseIcp(limit);
    const d = Number(days);
    if (a === undefined || m === undefined || !Number.isInteger(d)) return setBad(t("topup.badNumber"));
    setBad(undefined);
    save.mutate({ enabled, threshold_days: d, amount_e8s: a, monthly_limit_e8s: m });
  };
  return (
    <section aria-labelledby="topup" className={card}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="topup" className="text-lg font-semibold">
          {t("topup.title")}
        </h2>
        <button
          type="button"
          aria-pressed={enabled}
          onClick={() => setEnabled(!enabled)}
          className={"h-11 rounded-full border px-4 text-sm font-semibold " + (enabled ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 dark:border-slate-700")}
        >
          {enabled ? t("topup.on") : t("topup.off")}
        </button>
      </div>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("topup.help")}</p>
      <form onSubmit={submit} className="mt-3 space-y-3 text-sm">
        <div className="grid gap-3 sm:grid-cols-3">
          <label>
            {t("topup.threshold")}
            <input className={input} inputMode="numeric" value={days} onChange={(e) => setDays(e.target.value)} />
          </label>
          <label>
            {t("topup.amount")}
            <input className={input} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label>
            {t("topup.limit")}
            <input className={input} inputMode="decimal" value={limit} onChange={(e) => setLimit(e.target.value)} />
          </label>
        </div>
        <div className="rounded border border-slate-200 p-3 dark:border-slate-800">
          <p className="font-medium">{t("topup.account")}</p>
          <p className="break-all font-mono text-slate-700 dark:text-slate-300">{view.account.toText()}</p>
          <p className="text-xs text-slate-500">{t("topup.accountHelp")}</p>
        </div>
        {enabled && <p className="rounded bg-amber-50 px-3 py-2 text-amber-900 dark:bg-amber-950 dark:text-amber-200">{t("topup.confirmNote")}</p>}
        <button type="submit" className="h-11 rounded bg-teal-700 px-4 font-semibold text-white" disabled={save.isPending}>
          {t("topup.save")}
        </button>
        {bad && <p className="text-red-700">{bad}</p>}
        {save.isError && <p className="text-red-700">{save.error.message}</p>}
        {save.isSuccess && <p className="text-teal-700">{t("topup.saved")}</p>}
      </form>
      <h3 className="mt-4 font-semibold">{t("topup.history")}</h3>
      <p className="text-xs text-slate-500">{t("topup.spent", { amount: icp(view.spent_this_month_e8s), limit: icp(view.settings.monthly_limit_e8s) })}</p>
      {view.history.length === 0 ? (
        <p className="text-sm text-slate-500">{t("topup.none")}</p>
      ) : (
        <ul className="mt-1 divide-y divide-slate-200 text-sm dark:divide-slate-800">
          {view.history.map((e, i) => (
            <li key={i} className="flex flex-wrap justify-between gap-2 py-1">
              <span>
                {new Date(Number(e.at_ns / 1_000_000n)).toISOString().slice(0, 10)} · {t(KIND[e.kind])}
                {e.reason && <span className="text-slate-500"> · {e.reason}</span>}
              </span>
              <span className="font-medium">
                {e.amount_e8s > 0n ? icp(e.amount_e8s) : ""}
                {e.cycles !== undefined && ` → ${trillions(e.cycles)}`}
              </span>
            </li>
          ))}
        </ul>
      )}
      <p className="mt-2 text-xs text-slate-500">{t("topup.alerts")}</p>
    </section>
  );
}
