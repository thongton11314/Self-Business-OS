// Weekly digest schedule (#103): owners and admins choose the day and local
// hour the digest goes out, or turn it off. Saving also records this app's
// address so links in the email open it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { DigestSettingsView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";

/** Weekday 0 (Monday) to 6 in the current language; 1 Jan 2024 was a Monday. */
export function dayName(i: number): string {
  return new Date(2024, 0, 1 + i).toLocaleDateString(dateLocale(), { weekday: "long" });
}

/** "7:00 AM" in English, "07:00" in Vietnamese. */
export function hourLabel(h: number): string {
  return new Date(2024, 0, 1, h).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit" });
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
  const { t } = useT();
  const save = useMutation({
    mutationFn: async () => ok(await api.set_digest_settings(s, origin)),
    onSuccess: () => {
      setMsg(s.enabled ? t("digest.savedOn", { day: dayName(s.weekday), time: hourLabel(s.hour) }) : t("digest.savedOff"));
      qc.invalidateQueries({ queryKey: ["digest_settings"] });
    },
    onError: (e) => setMsg((e as Error).message),
  });
  const sel = "ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
  return (
    <section className="space-y-3">
      <h2 className="text-lg font-semibold">{t("digest.title")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("digest.help")}</p>
      <label className="block text-sm">
        <input type="checkbox" className="mr-2" checked={s.enabled} onChange={(e) => setS({ ...s, enabled: e.target.checked })} />
        {t("digest.send")}
      </label>
      <div className="flex flex-wrap gap-3 text-sm">
        <label>
          {t("digest.day")}
          <select className={sel} value={s.weekday} disabled={!s.enabled} onChange={(e) => setS({ ...s, weekday: Number(e.target.value) })}>
            {[0, 1, 2, 3, 4, 5, 6].map((i) => (
              <option key={i} value={i}>
                {dayName(i)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("digest.time")}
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
        {t("digest.save")}
      </button>
      {msg && <p className="text-sm">{msg}</p>}
    </section>
  );
}
