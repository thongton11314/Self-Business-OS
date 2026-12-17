// "My work" switch (#458, board 57): Owners and Global Admins (job or not, #731)
// and managers who also have a job switch between the business view (Home) and the same Today screen staff
// use for their own shift, clock, pay and requests. The side used last is kept
// on this device, so the app opens there next time.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { useT } from "../i18n";
import { isStaffOnly } from "../nav/menus";
import { RoleKey } from "../bindings/organization/enums";
import { useNodes } from "../shell/data";
import { useRoles } from "../shell/Shell";
import { dateLocale } from "../i18n";

export type Side = "business" | "mine";
const KEY = "bos.side";
const DAY_MS = 24 * 3600 * 1000;
const nsOf = (ms: number) => BigInt(Math.round(ms)) * 1_000_000n;
const clockText = (ns: bigint, zone?: string) => new Date(Number(ns / 1_000_000n)).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit", timeZone: zone });

/** The side this device opened last; "business" unless My work was picked. */
export function lastSide(): Side {
  try {
    return localStorage.getItem(KEY) === "mine" ? "mine" : "business";
  } catch {
    return "business";
  }
}

function remember(side: Side) {
  try {
    localStorage.setItem(KEY, side);
  } catch {
    /* private mode: nothing to keep */
  }
}

/** Owners and Global Admins always get My work, job or not (#731). */
export function isTop(roles: readonly RoleKey[]): boolean {
  return roles.includes(RoleKey.Owner) || roles.includes(RoleKey.Admin);
}

/** Whether the signed-in person gets My work (a current job, or Owner or Global Admin), and their open clock-in. */
export function useMyWork() {
  const { api, principal } = useAuth();
  const roles = useRoles();
  const q = useQuery({
    queryKey: ["my_work", principal],
    enabled: !!api && roles.length > 0 && !isStaffOnly(roles),
    queryFn: async () => {
      const now = Date.now();
      return ok(await api!.my_time(nsOf(now - DAY_MS), nsOf(now + DAY_MS)));
    },
    retry: false,
  });
  const shows = !isStaffOnly(roles) && ((q.data?.places.length ?? 0) > 0 || (q.isFetched && isTop(roles)));
  return { shows, open: q.data?.open, loaded: q.isFetched };
}

/** Business / My work, at the top of Home and Today. Hidden for people without a job, except owners and Global Admins. */
export function WorkSwitch({ side }: { side: Side }) {
  const { t } = useT();
  const { shows, loaded } = useMyWork();
  useEffect(() => {
    if (shows) remember(side);
    else if (loaded) remember("business");
  }, [shows, loaded, side]);
  if (!shows) return null;
  const tab = (s: Side, to: string, label: string) => (
    <Link
      to={to}
      aria-current={s === side ? "page" : undefined}
      className={`flex min-h-11 flex-1 items-center justify-center rounded-full px-4 text-sm font-semibold ${
        s === side ? "bg-teal-700 text-white" : "text-slate-700 hover:bg-white dark:text-slate-300 dark:hover:bg-slate-800"
      }`}
    >
      {label}
    </Link>
  );
  return (
    <nav aria-label={t("work.switch")} className="flex max-w-md gap-1 rounded-full bg-slate-100 p-1 dark:bg-slate-900">
      {tab("business", "/home", t("work.business"))}
      {tab("mine", "/today", t("work.mine"))}
    </nav>
  );
}

/** On Business while on the clock: where and since when, linking to My work. */
export function OnTheClock() {
  const { t } = useT();
  const { shows, open } = useMyWork();
  const nodes = useNodes(true).data ?? [];
  if (!shows || !open) return null;
  const place = nodes.find((n) => n.id === open.place_id);
  return (
    <Link to="/today" className="block rounded-lg border border-teal-300 bg-teal-50 p-3 text-sm text-teal-900 dark:border-teal-800 dark:bg-teal-950 dark:text-teal-100">
      <span className="font-semibold">● {t("time.clockedInAt", { place: place?.name ?? "", time: clockText(open.started_at_ns, place?.time_zone) })}</span>
      <span className="block">{t("work.openMine")}</span>
    </Link>
  );
}
