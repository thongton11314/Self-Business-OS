// Clock-in rules (#459, #460, board 58): Owners and Global Admins set, for the
// whole organization or one place, when people are clocked out automatically,
// how many clock-ins and outs in a day get flagged, and how far back staff can
// ask to fix their time, and how many minutes after a shift's start still count
// as on time in Team hours (#535). Empty follows the place above.
import { useState } from "react";
import type { ClockRulesView, NodeView } from "../bindings/organization/organization";
import { useT } from "../i18n";

const input = "min-h-11 w-24 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800";
const DEFAULTS = { auto_out_hours: 12, busy_punches: 6, fix_days: 7, late_grace_min: 5 };
type Field = keyof typeof DEFAULTS;
const FIELDS: [Field, "rules.autoOut" | "rules.busy" | "rules.fixDays" | "rules.grace"][] = [
  ["auto_out_hours", "rules.autoOut"],
  ["busy_punches", "rules.busy"],
  ["fix_days", "rules.fixDays"],
  ["late_grace_min", "rules.grace"],
];

export function ClockRules({ rules, nodes, onSave }: { rules: readonly ClockRulesView[]; nodes: readonly NodeView[]; onSave: (r: ClockRulesView) => Promise<unknown> }) {
  const { t } = useT();
  const places = nodes.filter((n) => !n.archived);
  const [node, setNode] = useState(places[0]?.id.toString() ?? "");
  const own = rules.find((r) => r.node_id.toString() === node);
  const [values, setValues] = useState<Record<Field, string>>({ auto_out_hours: "", busy_punches: "", fix_days: "", late_grace_min: "" });
  const [shownFor, setShownFor] = useState<string>();
  const [msg, setMsg] = useState("");
  if (shownFor !== node) {
    setShownFor(node);
    setValues({
      auto_out_hours: own?.auto_out_hours?.toString() ?? "",
      busy_punches: own?.busy_punches?.toString() ?? "",
      fix_days: own?.fix_days?.toString() ?? "",
      late_grace_min: own?.late_grace_min?.toString() ?? "",
    });
  }
  const num = (v: string) => (v.trim() === "" ? undefined : Number(v));
  return (
    <section aria-labelledby="rules-title" className="space-y-2">
      <h2 id="rules-title" className="text-lg font-semibold">
        {t("rules.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("rules.body")}</p>
      <label className="flex flex-col gap-1 text-sm">
        {t("rules.place")}
        <select className="min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900" value={node} onChange={(e) => setNode(e.target.value)}>
          {places.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      {FIELDS.map(([f, key]) => (
        <label key={f} className="flex flex-wrap items-center gap-2 text-sm">
          <span className="min-w-60">{t(key)}</span>
          <input
            type="number"
            inputMode="numeric"
            className={input}
            value={values[f]}
            placeholder={t("rules.default", { n: String(DEFAULTS[f]) })}
            onChange={(e) => setValues({ ...values, [f]: e.target.value })}
          />
        </label>
      ))}
      <button
        type="button"
        className={button}
        onClick={() => {
          setMsg("");
          void onSave({
            node_id: BigInt(node),
            auto_out_hours: num(values.auto_out_hours),
            busy_punches: num(values.busy_punches),
            fix_days: num(values.fix_days),
            late_grace_min: num(values.late_grace_min),
          })
            .then(() => setMsg(t("rules.saved")))
            .catch((e: Error) => setMsg(e.message));
        }}
      >
        {t("rules.save")}
      </button>
      {msg && (
        <p role="status" className="text-sm">
          {msg}
        </p>
      )}
    </section>
  );
}
