// "Me": the signed-in person's own profile fields and settings (#76). They change
// their preferred name, phone, legal name and emergency contact, and language,
// theme and display time zone. Never their job, which HR keeps.
import { MyPay } from "./PayStubs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { LanguageKey, ThemeKey, type MyProfileUpdate, type MyProfileView, type NodeView } from "../bindings/organization/organization";
import { initialTheme, saveTheme } from "../shell/theme";
import { Sensitive } from "../people/Sensitive";
import { useNodes } from "../shell/data";
import { PAY_LABEL, opt, placeName, titleText } from "./PeoplePage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

/** Applies a saved theme on this device; System follows the device. */
export function applyThemePref(t: ThemeKey): void {
  if (t === ThemeKey.Dark) saveTheme("dark");
  else if (t === ThemeKey.Light) saveTheme("light");
  else {
    localStorage.removeItem("bos.theme");
    saveTheme(initialTheme());
    localStorage.removeItem("bos.theme");
  }
}

export function MeProfile() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["my_profile", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  const zones = useQuery({ queryKey: ["time_zones"], enabled: !!api, queryFn: () => api!.time_zones() });
  const nodes = useNodes(true);
  const save = useMutation({
    mutationFn: async (u: MyProfileUpdate) => ok(await api!.update_my_profile(u)),
    onSuccess: (_r, u) => {
      applyThemePref(u.prefs.theme);
      return qc.invalidateQueries({ queryKey: key });
    },
  });
  if (q.isLoading) return <p>Loading your profile…</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  const me = q.data!.person;
  return (
    <>
      <MeProfileScreen profile={q.data!} zones={zones.data ?? []} nodes={nodes.data ?? []} onSave={(u) => save.mutateAsync(u)} />
      {me && (
        <div className="mt-6 max-w-2xl">
          <MyPay name={me.display_name} />
        </div>
      )}
      {me && api && (
        <div className="mt-6 max-w-2xl">
          <Sensitive api={api} personId={me.id} companies={(nodes.data ?? []).filter((n) => me.jobs.some((j) => j.company_id === n.id))} mine />
        </div>
      )}
    </>
  );
}

export function MeProfileScreen({ profile, zones, nodes, onSave }: { profile: MyProfileView; zones: readonly string[]; nodes: readonly NodeView[]; onSave: (u: MyProfileUpdate) => Promise<unknown> }) {
  const p = profile.person;
  const [name, setName] = useState(p?.display_name ?? "");
  const [phone, setPhone] = useState(p?.work_phone ?? "");
  const [legal, setLegal] = useState(p?.personal?.legal_name ?? "");
  const [ecName, setEcName] = useState(p?.personal?.emergency_name ?? "");
  const [ecPhone, setEcPhone] = useState(p?.personal?.emergency_phone ?? "");
  const [language, setLanguage] = useState(profile.prefs.language);
  const [theme, setTheme] = useState(profile.prefs.theme);
  const [zone, setZone] = useState(profile.prefs.time_zone ?? "");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setNote("");
    try {
      await onSave({
        ...(p
          ? {
              display_name: name,
              work_phone: opt(phone),
              personal: { legal_name: opt(legal), emergency_name: opt(ecName), emergency_phone: opt(ecPhone) },
            }
          : {}),
        prefs: { language, theme, time_zone: opt(zone) },
      });
      setNote("Saved.");
    } catch (err) {
      setNote((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  const field = (label: string, value: string, set: (v: string) => void, type = "text") => (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-slate-600 dark:text-slate-400">{label}</span>
      <input type={type} className={input} value={value} onChange={(e) => set(e.target.value)} />
    </label>
  );
  return (
    <form onSubmit={submit} aria-label="My profile" className="mt-6 space-y-5">
      {p ? (
        <>
          <h2 className="text-lg font-semibold">Profile</h2>
          <div className="grid gap-3 sm:grid-cols-2">
            {field("Name people see", name, setName)}
            {field("Work phone", phone, setPhone, "tel")}
            {field("Legal name", legal, setLegal)}
            {field("Emergency contact", ecName, setEcName)}
            {field("Emergency phone", ecPhone, setEcPhone, "tel")}
          </div>
          <h2 className="text-lg font-semibold">My job</h2>
          <ul className="space-y-1 text-sm">
            {p.jobs
              .filter((j) => j.current)
              .map((j) => (
                <li key={j.id.toString()}>
                  {titleText(j) || "No title"} · {placeName(j, nodes)} · {PAY_LABEL[j.pay_type]} · since {j.start_date}
                  {j.manager_name && ` · reports to ${j.manager_name}`}
                </li>
              ))}
          </ul>
          <p className="text-xs text-slate-500">HR keeps your job details. Ask them if something is wrong.</p>
        </>
      ) : (
        <p className="text-sm text-slate-600 dark:text-slate-400">You are not in the team directory yet. HR adds you there.</p>
      )}
      <h2 className="text-lg font-semibold">Settings</h2>
      <div className="grid gap-3 sm:grid-cols-3">
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">Language</span>
          <select className={input} value={language} onChange={(e) => setLanguage(e.target.value as LanguageKey)}>
            <option value={LanguageKey.English}>English</option>
            <option value={LanguageKey.Vietnamese}>Tiếng Việt (coming in Release 3)</option>
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">Theme</span>
          <select className={input} value={theme} onChange={(e) => setTheme(e.target.value as ThemeKey)}>
            <option value={ThemeKey.System}>Same as this device</option>
            <option value={ThemeKey.Light}>Light</option>
            <option value={ThemeKey.Dark}>Dark</option>
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">Show times in</span>
          <select className={input} value={zone} onChange={(e) => setZone(e.target.value)}>
            <option value="">Each place's own time zone</option>
            {zones.map((z) => (
              <option key={z} value={z}>
                {z.replace(/_/g, " ")}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="flex items-center gap-3">
        <button type="submit" className={primary} disabled={busy}>
          Save
        </button>
        {note && (
          <span role="status" className="text-sm">
            {note}
          </span>
        )}
      </div>
    </form>
  );
}
