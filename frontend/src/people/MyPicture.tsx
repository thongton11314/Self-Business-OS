// My profile (#389, board 47): someone with access but no directory record (the
// owner, say) tells the team who they are, and anyone adds or removes their picture.
import { useState, type FormEvent } from "react";
import { useT } from "../i18n";
import { Avatar } from "./Avatar";
import { PictureError } from "./picture";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";
const plain = "rounded-md border border-slate-300 px-3 py-1.5 text-sm hover:bg-slate-50 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

/** "Tell your team who you are": a name and work phone, then you're in the directory. */
export function JoinDirectory({ onJoin }: { onJoin: (name: string, phone?: string) => Promise<unknown> }) {
  const { t } = useT();
  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await onJoin(name.trim(), phone.trim() || undefined);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} aria-label={t("profile.joinTitle")} className="mt-6 max-w-2xl space-y-3 rounded-lg border border-teal-200 bg-teal-50 p-4 dark:border-teal-900 dark:bg-teal-950">
      <h2 className="text-lg font-semibold">{t("profile.joinTitle")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-300">{t("profile.joinWhy")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-sm">
          <span>{t("profile.name")}</span>
          <input className={input} required maxLength={120} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span>{t("profile.workPhone")}</span>
          <input className={input} type="tel" maxLength={40} value={phone} onChange={(e) => setPhone(e.target.value)} />
        </label>
      </div>
      <div className="flex items-center gap-3">
        <button type="submit" className={primary} disabled={busy || !name.trim()}>
          {t("profile.join")}
        </button>
        {error && (
          <span role="alert" className="text-sm text-red-700 dark:text-red-300">
            {error}
          </span>
        )}
      </div>
    </form>
  );
}

/** The picture, with Change and Remove. */
export function PictureCard({ name, fileId, onUpload, onRemove }: { name: string; fileId?: bigint; onUpload: (f: File) => Promise<unknown>; onRemove: () => Promise<unknown> }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const run = async (job: () => Promise<unknown>, saved: string) => {
    setBusy(true);
    setError("");
    setDone("");
    try {
      await job();
      setDone(saved);
    } catch (err) {
      setError(err instanceof PictureError ? t(err.message === "unreadable" ? "profile.pictureUnreadable" : "profile.pictureTooBig") : (err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label={t("profile.picture")} className="mt-6 flex items-center gap-4">
      <Avatar name={name} fileId={fileId} size="lg" />
      <div className="space-y-2">
        <div className="flex flex-wrap gap-2">
          <label className={`${plain} cursor-pointer`}>
            {fileId === undefined ? t("profile.addPicture") : t("profile.changePicture")}
            <input
              type="file"
              accept="image/*"
              className="sr-only"
              disabled={busy}
              aria-label={t("profile.picture")}
              onChange={(e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (f) void run(() => onUpload(f), t("profile.pictureSaved"));
              }}
            />
          </label>
          {fileId !== undefined && (
            <button type="button" className={plain} disabled={busy} onClick={() => void run(onRemove, t("profile.pictureRemoved"))}>
              {t("profile.removePicture")}
            </button>
          )}
        </div>
        <p className="text-xs text-slate-500">{busy ? t("profile.pictureSaving") : t("profile.pictureWho")}</p>
        {error && (
          <p role="alert" className="text-sm text-red-700 dark:text-red-300">
            {error}
          </p>
        )}
        {done && !error && (
          <p role="status" className="text-sm text-teal-700 dark:text-teal-300">
            {done}
          </p>
        )}
      </div>
    </section>
  );
}
