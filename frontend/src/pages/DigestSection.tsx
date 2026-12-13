// Weekly digest schedule (#103): owners and admins choose the day and local
// hour the digest goes out, or turn it off. Saving also records this app's
// address so links in the email open it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { DigestSettingsView } from "../bindings/organization/organization";

export const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export function hourLabel(h: number): string {
  const ampm = h < 12 ? "AM" : "PM";
  return `${h % 12 === 0 ? 12 : h % 12}:00 ${ampm}`;
}

export function DigestSection() {
  const { api } = useAuth();
  return api ? <DigestForm api={api} origin={window.location.origin} /> : null;
}

export function DigestForm({ api, origin }: { api: Pick<Api, "digest_settings" | "set_digest_settings">; origin: string }) {
  const current = useQuery({ queryKey: ["digest_settings"], queryFn: async () => ok(await api.digest_settings()), retry: false });
  if (!current.data) return null;
  return <DigestFields api={api} origin={origin} initial={current.data} />;
}

function DigestFields({ api, origin, initial }: { api: Pick<Api, "set_digest_settings">; origin: string; initial: DigestSettingsView }) {
  const qc = useQueryClient();
  const [s, setS] = useState<DigestSettingsView>(initial);
  const [msg, setMsg] = useState<string>();
  const save = useMutation({
    mutationFn: async () => ok(await api.set_digest_settings(s, origin)),
    onSuccess: () => {
      setMsg(s.enabled ? `Saved. The next digest goes out ${DAYS[s.weekday]} at ${hourLabel(s.hour)}, each person's local time.` : "Saved. The weekly digest is off.");
      qc.invalidateQueries({ queryKey: ["digest_settings"] });
    },
    onError: (e) => setMsg((e as Error).message),
  });
  const sel = "ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
  return (
    <section className="space-y-3">
      <h2 className="text-lg font-semibold">Weekly digest</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">
        The owner and each location manager with a work email get one email a week: cash, revenue by location, top alerts, approvals waiting and what's due. Managers see only their location.
      </p>
      <label className="block text-sm">
        <input type="checkbox" className="mr-2" checked={s.enabled} onChange={(e) => setS({ ...s, enabled: e.target.checked })} />
        Send the weekly digest
      </label>
      <div className="flex flex-wrap gap-3 text-sm">
        <label>
          Day
          <select className={sel} value={s.weekday} disabled={!s.enabled} onChange={(e) => setS({ ...s, weekday: Number(e.target.value) })}>
            {DAYS.map((d, i) => (
              <option key={d} value={i}>
                {d}
              </option>
            ))}
          </select>
        </label>
        <label>
          Time
          <select className={sel} value={s.hour} disabled={!s.enabled} onChange={(e) => setS({ ...s, hour: Number(e.target.value) })}>
            {Array.from({ length: 24 }, (_, h) => (
              <option key={h} value={h}>
                {hourLabel(h)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <button type="button" className="rounded bg-slate-900 px-3 py-1 text-sm text-white dark:bg-slate-100 dark:text-slate-900" disabled={save.isPending} onClick={() => save.mutate()}>
        Save schedule
      </button>
      {msg && <p className="text-sm">{msg}</p>}
    </section>
  );
}
