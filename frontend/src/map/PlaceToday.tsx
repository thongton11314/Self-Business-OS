// Today at one place, for the map's hover card (#549; mockup board 60c,
// decision 0073 #5). Ranked for a B2C owner: sales so far against a usual day
// of the same weekday, who is working against who was scheduled, what needs
// them here, and labor so far as a share of sales. Pointing at a pin shows it
// over the map; clicking or tapping a pin keeps it in the side panel, with
// directions on a phone. Read only when asked, so the map stays cheap.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ok, type Api } from "../api/organization";
import { PIN_COLOR, shownHealth } from "../home/health";
import { HealthKey, type MapPinView, type PlaceTodayView } from "../bindings/organization/organization";
import { money } from "../books/money";
import { getLang, useT } from "../i18n";

export const COLOR: Record<HealthKey, string> = { [HealthKey.Green]: "#16a34a", [HealthKey.Amber]: "#d97706", [HealthKey.Red]: "#dc2626" };
/** A pin's health as shown (#575): grey without sales or a target behind green. */
export const pinShown = (p: Pick<MapPinView, "health" | "revenue_cents" | "target_margin_bp">) => shownHealth(p.health, p.revenue_cents, p.target_margin_bp);
export const pinColor = (p: Pick<MapPinView, "health" | "revenue_cents" | "target_margin_bp">) => PIN_COLOR[pinShown(p)];

export type TodayApi = Partial<Pick<Api, "place_today">>;

/** The weekday of a YYYY-MM-DD date in the UI language ("Tuesday"). */
export function weekdayOf(day: string, lang = getLang()): string {
  return new Intl.DateTimeFormat(lang === "vi" ? "vi-VN" : "en-US", { weekday: "long", timeZone: "UTC" }).format(new Date(`${day}T12:00:00Z`));
}

const pct = (part: bigint, whole: bigint) => `${Math.round((Number(part) * 100) / Number(whole))}%`;

export function usePlaceToday(api: TodayApi, id?: bigint) {
  return useQuery({
    queryKey: ["place_today", id === undefined ? "" : String(id)],
    enabled: id !== undefined && typeof api.place_today === "function",
    staleTime: 60_000,
    queryFn: async () => ok(await api.place_today!(id!)),
    retry: false,
  });
}

/** The four lines of the card; parts the viewer can't see, or with no data, are left out. */
export function TodayLines({ pin, today }: { pin: MapPinView; today?: PlaceTodayView }) {
  const { t } = useT();
  const rows: { key: string; label: string; body: React.ReactNode }[] = [];
  if (today?.sales_cents !== undefined) {
    rows.push({
      key: "sales",
      label: t("loc.today.sales"),
      body: (
        <>
          <span className="font-semibold">{money(today.sales_cents)}</span>
          {today.usual_sales_cents !== undefined && <span className="block text-slate-500">{t("loc.today.usual", { weekday: weekdayOf(today.day), amount: money(today.usual_sales_cents) })}</span>}
        </>
      ),
    });
  }
  if (today?.on_now !== undefined) {
    const sched = today.scheduled_now ?? 0;
    rows.push({
      key: "staff",
      label: t("loc.today.onNow"),
      body: (
        <>
          <span className="font-semibold">{sched > 0 ? t("loc.today.onNowLine", { on: today.on_now, scheduled: sched }) : t("loc.today.clockedIn", { on: today.on_now })}</span>
          {today.not_in.length > 0 && <span className="block text-amber-700 dark:text-amber-400">{t("loc.today.notIn", { names: today.not_in.join(", ") })}</span>}
        </>
      ),
    });
  }
  if (pin.alerts.length > 0) {
    rows.push({
      key: "needs",
      label: t("loc.today.needs", { count: pin.alerts.length }),
      body: (
        <ul className="space-y-1">
          {pin.alerts.slice(0, 2).map((a) => (
            <li key={a.text}>
              <Link to={a.path} className="underline">
                {a.text}
              </Link>
            </li>
          ))}
        </ul>
      ),
    });
  }
  if (today?.labor_cents !== undefined) {
    const sales = today.sales_cents ?? 0n;
    rows.push({
      key: "labor",
      label: t("loc.today.labor"),
      body: (
        <>
          <span className="font-semibold">{sales > 0n ? t("loc.today.laborShare", { share: pct(today.labor_cents, sales) }) : t("loc.today.laborSoFar", { amount: money(today.labor_cents) })}</span>
          {today.month_labor_bp !== undefined && <span className="block text-slate-500">{t("loc.today.laborMonth", { share: `${Math.round(Number(today.month_labor_bp) / 100)}%` })}</span>}
        </>
      ),
    });
  }
  if (rows.length === 0) return <p className="text-slate-500">{today ? t("loc.today.empty") : t("loc.today.loading")}</p>;
  return (
    <ol className="space-y-2">
      {rows.map((r, i) => (
        <li key={r.key} className="grid grid-cols-[1.25rem_1fr] gap-x-2">
          <span aria-hidden className="text-slate-400">
            {i + 1}
          </span>
          <div>
            <span className="block text-xs uppercase tracking-wide text-slate-500">{r.label}</span>
            {r.body}
          </div>
        </li>
      ))}
    </ol>
  );
}

/** The card shown while pointing at a pin: a peek, so it takes no clicks. */
export function HoverCard({ api, pin }: { api: TodayApi; pin: MapPinView }) {
  const today = usePlaceToday(api, pin.node_id);
  const { t } = useT();
  return (
    <div role="status" aria-label={t("loc.today.title", { name: pin.name })} className="w-72 rounded-lg border border-slate-200 bg-white p-3 text-sm shadow-lg dark:border-slate-700 dark:bg-slate-900">
      <p className="font-semibold">
        <span className="mr-1 inline-block h-2.5 w-2.5 rounded-full" style={{ background: pinColor(pin) }} />
        {pin.name}
      </p>
      {pin.reason && <p className="mb-2 text-slate-500">{pin.reason}</p>}
      <div className="mt-2">
        <TodayLines pin={pin} today={today.data} />
      </div>
    </div>
  );
}

/** Directions from wherever the phone is, in Google Maps. */
export function directionsUrl(lat: number, lng: number): string {
  return `https://www.google.com/maps/dir/?api=1&destination=${lat.toFixed(6)},${lng.toFixed(6)}`;
}
