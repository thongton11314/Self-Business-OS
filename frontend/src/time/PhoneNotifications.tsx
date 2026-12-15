// Phone notifications (#487, decision 0064): on Me, a person turns shift
// reminders on for this phone. The browser asks for permission, the app's
// worker (/sw.js) subscribes at the phone's push service, and the canister keeps
// that address to send reminders to. Tasks and email keep coming either way.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useT } from "../i18n";

const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";

/** What this browser can do about notifications. */
export type PushSupport = "ok" | "unsupported" | "homeScreen" | "denied";

/** Whether this browser can get notifications, and if not, why. */
export function pushSupport(
  nav: { userAgent: string; serviceWorker?: unknown; standalone?: boolean } = navigator,
  win: { PushManager?: unknown; Notification?: { permission: string }; matchMedia?: (q: string) => { matches: boolean } } = window as never,
): PushSupport {
  const ios = /iPhone|iPad|iPod/.test(nav.userAgent);
  const installed = nav.standalone === true || win.matchMedia?.("(display-mode: standalone)").matches === true;
  if (!nav.serviceWorker || !win.PushManager || !win.Notification) {
    // iPhone has push only for apps added to the Home Screen (iOS 16.4 and later).
    return ios && !installed ? "homeScreen" : "unsupported";
  }
  if (win.Notification.permission === "denied") return "denied";
  return "ok";
}

/** A base64url key as bytes, for `applicationServerKey`. */
export function keyBytes(b64url: string): Uint8Array<ArrayBuffer> {
  const b64 = b64url
    .replace(/-/g, "+")
    .replace(/_/g, "/")
    .padEnd(Math.ceil(b64url.length / 4) * 4, "=");
  const bin = atob(b64);
  const out = new Uint8Array(new ArrayBuffer(bin.length));
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** A short name for this phone, shown in the list ("iPhone", "Android"...). */
export function deviceLabel(ua: string): string {
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  if (/Android/.test(ua)) return "Android";
  if (/Windows/.test(ua)) return "Windows";
  if (/Mac OS X|Macintosh/.test(ua)) return "Mac";
  return "Phone";
}

async function registration(): Promise<ServiceWorkerRegistration> {
  await navigator.serviceWorker.register("/sw.js");
  return navigator.serviceWorker.ready;
}

/** The switch on Me. */
export function PhoneNotifications({ api }: { api: Api }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [support] = useState(pushSupport);
  const [endpoint, setEndpoint] = useState<string | null>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [sent, setSent] = useState(false);
  const devices = useQuery({ queryKey: ["my_push_devices"], queryFn: async () => ok(await api.my_push_devices()) });

  // This phone's current subscription, if any.
  useEffect(() => {
    if (support !== "ok") return;
    let live = true;
    navigator.serviceWorker
      .getRegistration("/")
      .then((r) => r?.pushManager.getSubscription())
      .then((s) => live && setEndpoint(s?.endpoint ?? null))
      .catch(() => live && setEndpoint(null));
    return () => {
      live = false;
    };
  }, [support]);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await f();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      void qc.invalidateQueries({ queryKey: ["my_push_devices"] });
    }
  };

  const turnOn = () =>
    run(async () => {
      if ((await Notification.requestPermission()) !== "granted") throw new Error(t("push.blocked"));
      const reg = await registration();
      const key = ok(await api.push_key());
      const sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: keyBytes(key) });
      const json = sub.toJSON();
      ok(
        await api.push_subscribe({
          endpoint: sub.endpoint,
          p256dh: json.keys?.p256dh ?? "",
          auth: json.keys?.auth ?? "",
          label: deviceLabel(navigator.userAgent),
        }),
      );
      setEndpoint(sub.endpoint);
    });

  const turnOff = () =>
    run(async () => {
      const reg = await navigator.serviceWorker.getRegistration("/");
      const sub = await reg?.pushManager.getSubscription();
      if (sub) {
        ok(await api.push_unsubscribe(sub.endpoint));
        await sub.unsubscribe();
      }
      setEndpoint(null);
    });

  const test = () =>
    run(async () => {
      ok(await api.test_push());
      setSent(true);
    });

  const remove = (id: bigint) =>
    run(async () => {
      ok(await api.remove_push_device(id));
    });

  const on = !!endpoint;
  const others = devices.data ?? [];
  return (
    <section aria-labelledby="push-title" className="space-y-2">
      <h2 id="push-title" className="text-lg font-semibold">
        {t("push.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("push.help")}</p>
      {support === "homeScreen" && (
        <p role="note" className="text-sm">
          {t("push.homeScreen")}
        </p>
      )}
      {support === "unsupported" && (
        <p role="note" className="text-sm">
          {t("push.unsupported")}
        </p>
      )}
      {support === "denied" && (
        <p role="note" className="text-sm">
          {t("push.blocked")}
        </p>
      )}
      {support === "ok" && endpoint !== undefined && (
        <div className="flex flex-wrap gap-2">
          {on ? (
            <>
              <span className="flex min-h-11 items-center text-sm font-medium text-teal-800 dark:text-teal-300">{t("push.onHere")}</span>
              <button type="button" className={button} disabled={busy} onClick={() => void test()}>
                {t("push.test")}
              </button>
              <button type="button" className={button} disabled={busy} onClick={() => void turnOff()}>
                {t("push.turnOff")}
              </button>
            </>
          ) : (
            <button type="button" className={primary} disabled={busy} onClick={() => void turnOn()}>
              {t("push.turnOn")}
            </button>
          )}
        </div>
      )}
      {sent && (
        <p role="status" className="text-sm">
          {t("push.testSent")}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {others.length > 0 && (
        <div className="space-y-1">
          <h3 className="text-sm font-medium">{t("push.devices")}</h3>
          <ul className="space-y-1">
            {others.map((d) => (
              <li key={String(d.id)} className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
                <span className="min-w-0">{d.label}</span>
                <button type="button" className={button} disabled={busy} onClick={() => void remove(d.id)} aria-label={t("push.removeNamed", { name: d.label })}>
                  {t("push.remove")}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
