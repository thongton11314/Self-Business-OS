// "Me": the signed-in person's own profile fields and settings (#76). They change
// their preferred name, phone, legal name and emergency contact, and language,
// theme and display time zone. Never their job, which HR keeps.
import { MyPay } from "./PayStubs";
import { NearWorkSetting } from "../time/Schedule";
import { PhoneNotifications } from "../time/PhoneNotifications";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { LanguageKey, ThemeKey, type MyProfileUpdate, type MyProfileView, type NodeView } from "../bindings/organization/organization";
import { initialTheme, saveTheme } from "../shell/theme";
import { setLanguage, useT } from "../i18n";
import { Sensitive } from "../people/Sensitive";
import { useMe, useNodes } from "../shell/data";
import { FileKind } from "../bindings/organization/enums";
import { uploadFile } from "../api/files";
import { JoinDirectory, PictureCard } from "../people/MyPicture";
import { squarePicture } from "../people/picture";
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
  const { api, principal, files } = useAuth();
  const whoami = useMe();
  const qc = useQueryClient();
  const key = ["my_profile", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  const zones = useQuery({ queryKey: ["time_zones"], enabled: !!api, queryFn: () => api!.time_zones() });
  const nodes = useNodes(true);
  const { t } = useT();
  const save = useMutation({
    mutationFn: async (u: MyProfileUpdate) => ok(await api!.update_my_profile(u)),
    onSuccess: (_r, u) => {
      applyThemePref(u.prefs.theme);
      setLanguage(u.prefs.language === LanguageKey.Vietnamese ? "vi" : "en");
      return qc.invalidateQueries({ queryKey: key });
    },
  });
  if (q.isLoading) return <p>{t("profile.loading")}</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  const me = q.data!.person;
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: key }), qc.invalidateQueries({ queryKey: ["people"] })]);
  const join = async (name: string, phone?: string) => {
    ok(await api!.join_directory(name, phone ?? null));
    await refresh();
  };
  // Uploaded where the person has access; who may open it follows the person (#389).
  const upload = async (f: File) => {
    const node = whoami.data?.grants[0]?.node_id;
    if (node === undefined || !files) throw new Error(t("profile.pictureUnreadable"));
    const blob = await squarePicture(f);
    const up = await uploadFile(api!, files, new File([blob], "picture.jpg", { type: "image/jpeg" }), node, FileKind.Document);
    ok(await api!.set_my_picture(up.fileId));
    await refresh();
  };
  const remove = async () => {
    ok(await api!.set_my_picture(null));
    await refresh();
  };
  return (
    <>
      {me ? <PictureCard name={me.display_name} fileId={me.picture_file_id} onUpload={upload} onRemove={remove} /> : <JoinDirectory onJoin={join} />}
      <MeProfileScreen profile={q.data!} zones={zones.data ?? []} nodes={nodes.data ?? []} onSave={(u) => save.mutateAsync(u)} />
      {me && me.jobs.length > 0 && (
        <div className="mt-6 max-w-2xl">
          <NearWorkSetting />
        </div>
      )}
      {me && me.jobs.length > 0 && api && (
        <div className="mt-6 max-w-2xl">
          <PhoneNotifications api={api} />
        </div>
      )}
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
      {me && (
        <p className="mt-6 max-w-2xl">
          <a className="text-teal-700 underline dark:text-teal-300" href="/people/reviews?tab=mine">
            {t("perf.meLink")}
          </a>
        </p>
      )}
    </>
  );
}

export function MeProfileScreen({ profile, zones, nodes, onSave }: { profile: MyProfileView; zones: readonly string[]; nodes: readonly NodeView[]; onSave: (u: MyProfileUpdate) => Promise<unknown> }) {
  const p = profile.person;
  const { t } = useT();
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
      setNote(t("profile.saved"));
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
    <form onSubmit={submit} aria-label={t("profile.formLabel")} className="mt-6 space-y-5">
      {p ? (
        <>
          <h2 className="text-lg font-semibold">{t("profile.heading")}</h2>
          <div className="grid gap-3 sm:grid-cols-2">
            {field(t("profile.name"), name, setName)}
            {field(t("profile.workPhone"), phone, setPhone, "tel")}
            {field(t("profile.legalName"), legal, setLegal)}
            {field(t("profile.emergencyName"), ecName, setEcName)}
            {field(t("profile.emergencyPhone"), ecPhone, setEcPhone, "tel")}
          </div>
          <h2 className="text-lg font-semibold">{t("profile.myJob")}</h2>
          <ul className="space-y-1 text-sm">
            {p.jobs
              .filter((j) => j.current)
              .map((j) => (
                <li key={j.id.toString()}>
                  {titleText(j) || t("profile.noTitle")} · {placeName(j, nodes)} · {PAY_LABEL[j.pay_type]} · {t("profile.since", { date: j.start_date })}
                  {j.manager_name && ` · ${t("profile.reportsTo", { name: j.manager_name })}`}
                </li>
              ))}
          </ul>
          <p className="text-xs text-slate-500">{t("profile.hrKeeps")}</p>
        </>
      ) : (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("profile.notInDirectory")}</p>
      )}
      <h2 className="text-lg font-semibold">{t("profile.settings")}</h2>
      <div className="grid gap-3 sm:grid-cols-3">
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">{t("lang.label")}</span>
          <select className={input} value={language} onChange={(e) => setLanguage(e.target.value as LanguageKey)}>
            <option value={LanguageKey.English}>{t("lang.en")}</option>
            <option value={LanguageKey.Vietnamese}>{t("lang.vi")}</option>
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">{t("profile.theme")}</span>
          <select className={input} value={theme} onChange={(e) => setTheme(e.target.value as ThemeKey)}>
            <option value={ThemeKey.System}>{t("profile.themeSystem")}</option>
            <option value={ThemeKey.Light}>{t("theme.light")}</option>
            <option value={ThemeKey.Dark}>{t("theme.dark")}</option>
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-slate-600 dark:text-slate-400">{t("profile.timesIn")}</span>
          <select className={input} value={zone} onChange={(e) => setZone(e.target.value)}>
            <option value="">{t("profile.eachPlace")}</option>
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
          {t("profile.save")}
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
