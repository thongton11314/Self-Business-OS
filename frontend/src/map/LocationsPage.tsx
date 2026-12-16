// Locations (#102; design doc "Locations map", decision 0020 #3, mockup board
// 3b): every office and location the viewer's grants reach, colored by health
// with the reason, on a Google map (once the owner connects a key) or the open
// map, with clusters when zoomed out and a side panel of the month's numbers.
// Admins place pins by address search or by clicking the map. Picking a search
// result for an office or location also offers its name and address (#419).
// The Google search sits on top of the map, like Google Maps: pick a result,
// the map jumps there, then say which place it is (#501). The open map drags.
// With the map off
// or no key, no map script loads: the list still shows every place.
// Client job sites (#330; board 40) show beside them in orange, with chips to
// show our locations, client job sites, or only sites visited this week.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HealthKey, MapProviderKey, type JobSiteView, type MapPinView, type MapView } from "../bindings/organization/organization";
import { money } from "../books/money";
import { cluster, fitZoom, fromE6, project, toE6, unproject, type Point } from "./geo";
import { geocode, loadGoogleMaps, metres, placesSearch, type Found, type Google, type Suggestion } from "./google";
import { getLang, translate, useT, type MessageKey } from "../i18n";
import { COLOR, directionsUrl, pinColor, pinShown, HoverCard, TodayLines, usePlaceToday, type TodayApi } from "./PlaceToday";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
export { COLOR };
const WORD_KEY: Record<HealthKey, MessageKey> = { [HealthKey.Green]: "home.health.green", [HealthKey.Amber]: "home.health.amber", [HealthKey.Red]: "home.health.red" };
const word = (h: HealthKey) => translate(getLang(), WORD_KEY[h]);
const pinLabel = (count: number, name: string, h: HealthKey) => (count > 1 ? translate(getLang(), "loc.places", { count }) : translate(getLang(), "home.placeLabel", { name, health: word(h) }));

type Placed = MapPinView & Point;
type PlacedSite = JobSiteView & Point;
type MapApi = Pick<Api, "locations_map" | "set_map_pin" | "set_map_provider" | "set_client_site_pin" | "update_node" | "confirm_place_owner" | "place_today">;
export type { Found };
/** What is being placed: an office or location, or a client job site. */
type Target = { kind: "node" | "site"; id: bigint; name: string; unplaced?: boolean };
export const SITE_COLOR = "#c2410c";

/** Metres as miles for the list. */
export const miles = (m: bigint) => `${(Number(m) / 1609.344).toFixed(1)} mi`;

function placedSites(sites: readonly JobSiteView[]): PlacedSite[] {
  return sites.filter((s) => s.lat_e6 !== undefined && s.lng_e6 !== undefined).map((s) => ({ ...s, lat: fromE6(s.lat_e6!), lng: fromE6(s.lng_e6!) }));
}

function placed(pins: readonly MapPinView[]): Placed[] {
  return pins.filter((p) => p.lat_e6 !== undefined && p.lng_e6 !== undefined).map((p) => ({ ...p, lat: fromE6(p.lat_e6!), lng: fromE6(p.lng_e6!) }));
}

export function LocationsPage({ load = loadGoogleMaps }: { load?: (key: string) => Promise<Google> }) {
  const { api, principal } = useAuth();
  const map = useQuery({ queryKey: ["locations_map", principal], enabled: !!api, queryFn: async () => ok(await api!.locations_map()), retry: false });
  const { t } = useT();
  return (
    <section className="space-y-4">
      <h1 className="text-2xl font-semibold">{t("loc.title")}</h1>
      {map.isLoading && <p className="text-slate-500">{t("loc.loading")}</p>}
      {map.isError && <p className="text-slate-500">{t("loc.error")}</p>}
      {map.data && api && <LocationsBody api={api} view={map.data} load={load} />}
    </section>
  );
}

export function LocationsBody({ api, view, load }: { api: MapApi; view: MapView; load: (key: string) => Promise<Google> }) {
  const [selected, setSelected] = useState<bigint>();
  const [placing, setPlacing] = useState<Target>();
  const [showLoc, setShowLoc] = useState(true);
  const [showSites, setShowSites] = useState(true);
  const [weekOnly, setWeekOnly] = useState(false);
  const [site, setSite] = useState<bigint>();
  const [found, setFound] = useState<Found>();
  const [focus, setFocus] = useState<Point>();
  const [choosing, setChoosing] = useState(false);
  // Pointing at a pin shows today there (#549).
  const [hover, setHover] = useState<bigint>();
  const { t, tn } = useT();
  const qc = useQueryClient();
  const pin = useMutation({
    mutationFn: async (a: { target: Target; at: Point; search: boolean }) =>
      ok(
        a.target.kind === "node" ? await api.set_map_pin(a.target.id, toE6(a.at.lat), toE6(a.at.lng), a.search) : await api.set_client_site_pin(a.target.id, toE6(a.at.lat), toE6(a.at.lng), a.search),
      ),
    onSuccess: () => {
      setPlacing(undefined);
      setFound(undefined);
      setFocus(undefined);
      return qc.invalidateQueries({ queryKey: ["locations_map"] });
    },
  });
  // Pin first, then the name and address, so a refused rename still leaves the
  // pin; then the owner's "I own or run this business" goes in the audit trail (#544).
  const fill = useMutation({
    mutationFn: async (a: { id: bigint; at: Point; name?: string; address?: string; placeId?: string }) => {
      ok(await api.set_map_pin(a.id, toE6(a.at.lat), toE6(a.at.lng), true));
      if (a.name !== undefined) ok(await api.update_node(a.id, { name: a.name, address: a.address }));
      if (a.placeId) ok(await api.confirm_place_owner(a.id, a.placeId));
    },
    onSettled: () => Promise.all([qc.invalidateQueries({ queryKey: ["locations_map"] }), qc.invalidateQueries({ queryKey: ["nodes"] }), qc.invalidateQueries({ queryKey: ["setup"] })]),
    onSuccess: () => {
      setPlacing(undefined);
      setFound(undefined);
      setFocus(undefined);
    },
  });
  const pins = showLoc ? placed(view.pins) : [];
  const sites = showSites ? view.sites.filter((x) => !weekOnly || x.this_week) : [];
  const sitePins = placedSites(sites);
  const counts = { on: view.pins.filter((p) => pinShown(p) === "good").length, off: view.pins.filter((p) => pinShown(p) !== "good").length };
  const chosen = view.pins.find((p) => p.node_id === selected);
  const hovered = hover === selected ? undefined : view.pins.find((p) => p.node_id === hover);
  const onMapClick = placing !== undefined ? (at: Point) => pin.mutate({ target: placing, at, search: false }) : undefined;
  const pickSite = (id: bigint) => {
    setSite(id);
    setSelected(undefined);
  };
  const chip = (on: boolean, label: string, flip: () => void) => (
    <button
      type="button"
      aria-pressed={on}
      onClick={flip}
      className={
        "h-11 rounded-full border px-4 text-sm font-semibold " + (on ? "border-teal-700 bg-teal-50 text-teal-900 dark:bg-teal-950 dark:text-teal-100" : "border-slate-300 dark:border-slate-700")
      }
    >
      {label}
    </button>
  );
  // The search is for the business's own storefronts and offices (B2C first);
  // client job sites are placed from their own list (#544).
  const editable: Target[] = view.pins.filter((p) => p.can_edit).map((p) => ({ kind: "node" as const, id: p.node_id, name: p.name, unplaced: p.lat_e6 === undefined }));
  const google = view.provider === MapProviderKey.Google ? view.google_key : undefined;
  const onFound = (f: Found) => {
    setFocus(f.at);
    if (placing?.kind === "site") pin.mutate({ target: placing, at: f.at, search: true });
    else setFound(f);
  };
  const cancel = () => {
    setPlacing(undefined);
    setFound(undefined);
    setFocus(undefined);
    setChoosing(false);
  };
  const fromAddress = useAddressPoints(google ? () => load(google) : undefined, view.pins);
  // Google with no key yet shows the open map (#516, decision 0027) until a key is added.
  const openMap = view.provider === MapProviderKey.Open || (view.provider === MapProviderKey.Google && !view.google_key);
  const showMap = view.provider !== MapProviderKey.Off;
  return (
    <div className="space-y-4">
      <p className="text-sm text-slate-600 dark:text-slate-400">{tn("loc.counts", counts.off, { ok: counts.on })}</p>
      {view.sites.length > 0 && (
        <div role="group" aria-label={t("loc.show")} className="flex flex-wrap gap-2">
          {chip(showLoc, t("loc.ourLocations"), () => setShowLoc(!showLoc))}
          {chip(showSites, t("loc.jobSites"), () => setShowSites(!showSites))}
          {chip(weekOnly, t("loc.thisWeek"), () => setWeekOnly(!weekOnly))}
        </div>
      )}
      {view.provider === MapProviderKey.Google && !view.google_key && view.pins.length > 0 && (
        <p className={card + " text-sm"}>
          {t("loc.needKeyOpen")}{" "}
          <Link to="/admin/integrations" className="underline">
            {t("loc.integrations")}
          </Link>
          {getLang() === "vi" ? "" : " "}
          {t("loc.page")}
        </p>
      )}
      {google && editable.length > 0 && (
        <AddressSearch
          load={() => load(google)}
          placing={placing?.name}
          onFound={(f) => {
            setChoosing(false);
            onFound(f);
          }}
          onDropPin={() => (placing ? undefined : setChoosing(true))}
        />
      )}
      {placing === undefined && !found && choosing && <WhichPlace places={editable} busy={false} onPick={(x) => (setChoosing(false), setPlacing(x))} onCancel={cancel} />}
      {placing === undefined && found && (
        <WhichPlace
          found={found}
          places={editable}
          busy={pin.isPending}
          onPick={(x) => (x.kind === "node" ? setPlacing(x) : pin.mutate({ target: x, at: found.at, search: true }))}
          onCancel={cancel}
        />
      )}
      {placing?.kind === "node" && found && (
        <FoundReview
          key={`${found.at.lat},${found.at.lng}`}
          current={placing.name}
          found={found}
          busy={pin.isPending || fill.isPending}
          onSave={(name, address) => fill.mutate({ id: placing.id, at: found.at, name, address, placeId: found.placeId })}
          onPinOnly={() => fill.mutate({ id: placing.id, at: found.at, placeId: found.placeId })}
          onCancel={cancel}
        />
      )}
      {fill.isError && <p className="text-sm text-red-700">{fill.error.message}</p>}
      {placing === undefined && !found && <AutoPlace pins={view.pins} points={fromAddress} onPlace={(id, at) => api.set_map_pin(id, toE6(at.lat), toE6(at.lng), true).then(ok)} />}
      {placing !== undefined && <p className="text-sm font-medium">{t("loc.clickWhere", { name: placing.name })}</p>}
      <div className="grid gap-4 lg:grid-cols-[1fr_18rem]">
        <div>
          <div className="relative">
            {showMap && view.provider === MapProviderKey.Google && view.google_key && (
              <GoogleMapView apiKey={view.google_key} load={load} focus={focus} pins={pins} sites={sitePins} onPick={setSelected} onHover={setHover} onPickSite={pickSite} onMapClick={onMapClick} />
            )}
            {showMap && openMap && <OpenMap pins={pins} sites={sitePins} onPick={setSelected} onHover={setHover} onPickSite={pickSite} onMapClick={onMapClick} />}
            {showMap && hovered && (
              <div className="pointer-events-none absolute left-3 top-3 z-10 hidden md:block">
                <HoverCard api={api} pin={hovered} />
              </div>
            )}
          </div>
          {showLoc && (
            <PlaceList
              pins={view.pins}
              selected={selected}
              onPick={setSelected}
              onPlace={(id) => setPlacing({ kind: "node", id, name: view.pins.find((p) => p.node_id === id)?.name ?? "" })}
              points={fromAddress}
              onMoveToAddress={(id, at) => pin.mutate({ target: { kind: "node", id, name: "" }, at, search: true })}
            />
          )}
        </div>
        <div className="space-y-4">
          {chosen && <SidePanel api={api} p={chosen} />}
          {showSites && view.sites.length > 0 && (
            <JobSiteList sites={sites} selected={site} onPick={pickSite} onPlace={(x) => setPlacing({ kind: "site", id: x.id, name: `${x.client_name} · ${x.name}` })} />
          )}
        </div>
      </div>
      {placing !== undefined && <ManualPin onSet={(at) => pin.mutate({ target: placing, at, search: false })} onCancel={cancel} />}
      {pin.isError && <p className="text-sm text-red-700">{pin.error.message}</p>}
      {view.can_configure && <ProviderSetting api={api} current={view.provider} />}
    </div>
  );
}

/** A pin further than this from its saved address is flagged (#544). */
export const FAR_M = 1609;

export function PlaceList({
  pins,
  selected,
  onPick,
  onPlace,
  points,
  onMoveToAddress,
}: {
  pins: readonly MapPinView[];
  selected?: bigint;
  onPick: (id: bigint) => void;
  onPlace: (id: bigint) => void;
  points?: ReadonlyMap<bigint, Point>;
  onMoveToAddress?: (id: bigint, at: Point) => void;
}) {
  const { t } = useT();
  const far = (p: MapPinView) => {
    const at = points?.get(p.node_id);
    if (!at || p.lat_e6 === undefined || p.lng_e6 === undefined) return undefined;
    return metres(at, { lat: fromE6(p.lat_e6), lng: fromE6(p.lng_e6) }) > FAR_M ? at : undefined;
  };
  if (pins.length === 0) return <p className={card}>{t("loc.none")}</p>;
  return (
    <ul className={card + " mt-3 divide-y divide-slate-200 dark:divide-slate-800"}>
      {pins.map((p) => (
        <li key={String(p.node_id)} aria-label={pinLabel(1, p.name, p.health)} className={"flex items-start justify-between gap-2 py-2" + (p.node_id === selected ? " font-medium" : "")}>
          <button type="button" className="text-left" onClick={() => onPick(p.node_id)}>
            <span className="mr-2 inline-block h-2.5 w-2.5 rounded-full" style={{ background: pinColor(p) }} />
            {p.name}
            {p.reason && <span className="block text-sm text-slate-500">{p.reason}</span>}
            {p.can_edit && far(p) && <span className="block text-sm font-semibold text-amber-700 dark:text-amber-400">{t("loc.farFromAddress", { address: p.address ?? "" })}</span>}
          </button>
          {p.can_edit && far(p) && onMoveToAddress ? (
            <button type="button" className="h-11 shrink-0 rounded border border-slate-300 px-3 text-sm dark:border-slate-700" onClick={() => onMoveToAddress(p.node_id, far(p)!)}>
              {t("loc.moveToAddress")}
            </button>
          ) : (
            p.can_edit && (
              <button type="button" className="shrink-0 text-xs underline" onClick={() => onPlace(p.node_id)}>
                {p.lat_e6 === undefined ? t("loc.place") : t("loc.move")}
              </button>
            )
          )}
        </li>
      ))}
    </ul>
  );
}

export function JobSiteList({ sites, selected, onPick, onPlace }: { sites: readonly JobSiteView[]; selected?: bigint; onPick: (id: bigint) => void; onPlace: (s: JobSiteView) => void }) {
  const { t } = useT();
  return (
    <section className={card + " space-y-2 text-sm"} aria-label={t("loc.jobSitesList", { count: sites.length })}>
      <h2 className="text-lg font-semibold">{t("loc.jobSitesList", { count: sites.length })}</h2>
      {sites.length === 0 && <p className="text-slate-500">{t("loc.noSites")}</p>}
      <ul className="divide-y divide-slate-200 dark:divide-slate-800">
        {sites.map((x) => (
          <li key={String(x.id)} className={"flex items-start justify-between gap-2 py-2" + (x.id === selected ? " font-medium" : "")}>
            <button type="button" className="text-left" onClick={() => onPick(x.id)}>
              <span className="mr-2 inline-block h-2.5 w-2.5 rounded-full" style={{ background: SITE_COLOR }} />
              {x.client_name} · {x.name}
              <span className="block text-slate-500">{x.address}</span>
              <span className="block text-xs text-slate-500">
                {x.next_visit_on ? t("loc.nextVisit", { date: x.next_visit_on, note: x.next_visit_note }) : t("loc.noVisit")}
                {x.nearest_name && x.nearest_m !== undefined && ` · ${t("loc.nearest", { name: x.nearest_name, distance: miles(x.nearest_m) })}`}
              </span>
            </button>
            {x.can_edit && (
              <button type="button" className="shrink-0 text-xs underline" onClick={() => onPlace(x)}>
                {x.lat_e6 === undefined ? t("loc.place") : t("loc.move")}
              </button>
            )}
          </li>
        ))}
      </ul>
      <Link to="/books" className="underline">
        {t("loc.addSite")}
      </Link>
      <p className="text-xs text-slate-500">{t("loc.sitesNote")}</p>
    </section>
  );
}

function SidePanel({ api, p }: { api: TodayApi; p: MapPinView }) {
  const pct = (bp?: bigint) => (bp === undefined ? "—" : `${(Number(bp) / 100).toFixed(1)}%`);
  const { t } = useT();
  const today = usePlaceToday(api, p.node_id);
  return (
    <aside className={card + " space-y-2 text-sm"} aria-label={t("loc.details", { name: p.name })}>
      <h2 className="text-lg font-semibold">{p.name}</h2>
      {p.address && <p className="text-slate-500">{p.address}</p>}
      <p>
        <span className="mr-1 inline-block h-2.5 w-2.5 rounded-full" style={{ background: pinColor(p) }} />
        {p.reason ?? t("loc.onTrack")}
      </p>
      <section aria-label={t("loc.today.title", { name: p.name })} className="border-y border-slate-200 py-2 dark:border-slate-800">
        <TodayLines pin={p} today={today.data} />
      </section>
      <dl className="grid grid-cols-2 gap-1">
        <dt className="text-slate-500">{t("loc.revenue")}</dt>
        <dd>{money(p.revenue_cents)}</dd>
        <dt className="text-slate-500">{t("loc.expenses")}</dt>
        <dd>{money(p.expense_cents)}</dd>
        <dt className="text-slate-500">{t("loc.margin")}</dt>
        <dd>{t("loc.marginLine", { margin: pct(p.margin_bp), target: pct(p.target_margin_bp) })}</dd>
      </dl>
      <div className="flex flex-wrap gap-x-4 gap-y-2">
        <Link to="/reports" className="underline">
          {t("loc.reports")}
        </Link>
        {p.lat_e6 !== undefined && p.lng_e6 !== undefined && (
          <a href={directionsUrl(fromE6(p.lat_e6), fromE6(p.lng_e6))} target="_blank" rel="noreferrer" className="underline">
            {t("loc.directions")}
          </a>
        )}
      </div>
    </aside>
  );
}

/** The open map: OpenStreetMap tiles with pins and clusters, drawn here. */
export function OpenMap({
  pins,
  sites = [],
  onPick,
  onHover,
  onPickSite,
  onMapClick,
}: {
  pins: readonly Placed[];
  sites?: readonly PlacedSite[];
  onPick: (id: bigint) => void;
  onHover?: (id?: bigint) => void;
  onPickSite?: (id: bigint) => void;
  onMapClick?: (at: Point) => void;
}) {
  // The box's real width (phones are narrower than 640), so pins sit in the visible middle (#501).
  const box = useRef<HTMLDivElement>(null);
  const [W, setW] = useState(640);
  const H = 400;
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => el.clientWidth > 0 && setW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const all = useMemo(() => [...pins, ...sites], [pins, sites]);
  const fit = useMemo(() => fitZoom(all, W, H), [all, W]);
  // Keyed on the coordinates, not the array, so a parent re-render doesn't undo a drag.
  const homeKey = all.length ? `${all.reduce((a, p) => a + p.lat, 0) / all.length},${all.reduce((a, p) => a + p.lng, 0) / all.length}` : "39.5,-98.35";
  const home = useMemo(() => {
    const [lat, lng] = homeKey.split(",").map(Number);
    return { lat, lng };
  }, [homeKey]);
  const [zoom, setZoom] = useState(fit);
  const [center, setCenter] = useState<Point>(home);
  const { t } = useT();
  useEffect(() => setZoom(fit), [fit]);
  useEffect(() => setCenter(home), [home]);
  // Dragging pans; a press that barely moves is still a click (places a pin).
  const drag = useRef<{ x: number; y: number; at: { x: number; y: number }; moved: boolean }>(undefined);
  const dragged = useRef(false);
  const c = project(center, zoom);
  const left = c.x - W / 2;
  const top = c.y - H / 2;
  const tiles = [];
  const max = 2 ** zoom;
  for (let tx = Math.floor(left / 256); tx <= Math.floor((left + W) / 256); tx++)
    for (let ty = Math.floor(top / 256); ty <= Math.floor((top + H) / 256); ty++)
      if (ty >= 0 && ty < max) tiles.push({ tx, ty, x: tx * 256 - left, y: ty * 256 - top, src: `https://tile.openstreetmap.org/${zoom}/${((tx % max) + max) % max}/${ty}.png` });
  return (
    <div ref={box} className="relative touch-none overflow-hidden rounded-lg border border-slate-200 dark:border-slate-800" style={{ width: "100%", height: H }} data-testid="open-map">
      {/* Clicking the map places a pin; the address search beside it is the keyboard way to do the same. */}
      {/* oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions */}
      <div
        className="absolute inset-0"
        onPointerDown={(e) => {
          drag.current = { x: e.clientX, y: e.clientY, at: c, moved: false };
          dragged.current = false;
          e.currentTarget.setPointerCapture?.(e.pointerId);
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          const dx = e.clientX - d.x;
          const dy = e.clientY - d.y;
          if (!d.moved && Math.hypot(dx, dy) < 5) return;
          d.moved = true;
          dragged.current = true;
          setCenter(unproject(d.at.x - dx, d.at.y - dy, zoom));
        }}
        onPointerUp={() => (drag.current = undefined)}
        onPointerCancel={() => (drag.current = undefined)}
        onClick={(e) => {
          if (dragged.current) return void (dragged.current = false);
          if (!onMapClick) return;
          const r = e.currentTarget.getBoundingClientRect();
          onMapClick(unproject(left + e.clientX - r.left, top + e.clientY - r.top, zoom));
        }}
        style={{ cursor: onMapClick ? "crosshair" : "grab" }}
      >
        {tiles.map((t) => (
          <img key={`${t.tx}-${t.ty}`} src={t.src} alt="" width={256} height={256} className="absolute max-w-none" style={{ left: t.x, top: t.y }} />
        ))}
      </div>
      {cluster(pins, zoom).map((g) => {
        const q = project(g[0], zoom);
        const worst = g.reduce((a, p) => (p.health === HealthKey.Red || (p.health === HealthKey.Amber && a !== HealthKey.Red) ? p.health : a), HealthKey.Green as HealthKey);
        return (
          <button
            key={String(g[0].node_id)}
            type="button"
            aria-label={pinLabel(g.length, g[0].name, g[0].health)}
            className="absolute -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white text-xs font-semibold text-white shadow"
            style={{ left: q.x - left, top: q.y - top, background: g.length === 1 ? pinColor(g[0]) : COLOR[worst], width: g.length > 1 ? 28 : 16, height: g.length > 1 ? 28 : 16 }}
            onMouseEnter={() => g.length === 1 && onHover?.(g[0].node_id)}
            onMouseLeave={() => onHover?.(undefined)}
            onFocus={() => g.length === 1 && onHover?.(g[0].node_id)}
            onBlur={() => onHover?.(undefined)}
            onClick={() => {
              if (g.length === 1) return onPick(g[0].node_id);
              setCenter({ lat: g.reduce((a, p) => a + p.lat, 0) / g.length, lng: g.reduce((a, p) => a + p.lng, 0) / g.length });
              setZoom(Math.min(zoom + 2, 15));
            }}
          >
            {g.length > 1 ? g.length : ""}
          </button>
        );
      })}
      {sites.map((x) => {
        const q = project(x, zoom);
        return (
          <button
            key={`site-${String(x.id)}`}
            type="button"
            aria-label={translate(getLang(), "loc.siteLabel", { client: x.client_name, name: x.name })}
            className="absolute -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow"
            style={{ left: q.x - left, top: q.y - top, background: SITE_COLOR, width: 14, height: 14 }}
            onClick={() => onPickSite?.(x.id)}
          />
        );
      })}
      <div className="absolute right-2 top-2 flex flex-col gap-1">
        <button type="button" aria-label={t("loc.zoomIn")} className="h-11 w-11 rounded bg-white text-xl text-slate-900 shadow" onClick={() => setZoom(Math.min(zoom + 1, 15))}>
          +
        </button>
        <button type="button" aria-label={t("loc.zoomOut")} className="h-11 w-11 rounded bg-white text-xl text-slate-900 shadow" onClick={() => setZoom(Math.max(zoom - 1, 2))}>
          −
        </button>
      </div>
      <p className="absolute bottom-0 right-0 bg-white/80 px-1 text-[10px] text-slate-700">
        © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> {t("loc.contributors")}
      </p>
    </div>
  );
}

function GoogleMapView({
  apiKey,
  load,
  focus,
  pins,
  sites = [],
  onPick,
  onHover,
  onPickSite,
  onMapClick,
}: {
  apiKey: string;
  load: (key: string) => Promise<Google>;
  focus?: Point;
  pins: readonly Placed[];
  sites?: readonly PlacedSite[];
  onPick: (id: bigint) => void;
  onHover?: (id?: bigint) => void;
  onPickSite?: (id: bigint) => void;
  onMapClick?: (at: Point) => void;
}) {
  const el = useRef<HTMLDivElement>(null);
  const [err, setErr] = useState<string>();
  const state = useRef<{ g?: Google; map?: Google; markers: Google[]; found?: Google }>({ markers: [] });
  // A searched place: move there and mark it, like Google Maps (#501).
  const show = (at?: Point) => {
    const { g, map, found } = state.current;
    if (!g || !map) return;
    found?.setMap(null);
    state.current.found = undefined;
    if (!at) return;
    map.panTo(at);
    map.setZoom(16);
    state.current.found = new g.maps.Marker({ map, position: at });
  };
  const focusRef = useRef(focus);
  focusRef.current = focus;
  const click = useRef(onMapClick);
  click.current = onMapClick;
  useEffect(() => {
    let live = true;
    load(apiKey)
      .then((g) => {
        if (!live || !el.current) return;
        const map = new g.maps.Map(el.current, { center: { lat: 39.5, lng: -98.35 }, zoom: 4, mapTypeControl: false, streetViewControl: false });
        map.addListener("click", (e: Google) => click.current?.({ lat: e.latLng.lat(), lng: e.latLng.lng() }));
        state.current = { g, map, markers: [] };
        const draw = () => {
          for (const m of state.current.markers) m.setMap(null);
          state.current.markers = cluster(pinsRef.current, map.getZoom() ?? 4).map((grp) => {
            const worst = grp.some((p) => p.health === HealthKey.Red) ? HealthKey.Red : grp.some((p) => p.health === HealthKey.Amber) ? HealthKey.Amber : HealthKey.Green;
            const m = new g.maps.Marker({
              map,
              position: { lat: grp[0].lat, lng: grp[0].lng },
              title: pinLabel(grp.length, grp[0].name, grp[0].health),
              label: grp.length > 1 ? { text: String(grp.length), color: "#fff" } : undefined,
              icon: {
                path: g.maps.SymbolPath.CIRCLE,
                scale: grp.length > 1 ? 14 : 8,
                fillColor: grp.length === 1 ? pinColor(grp[0]) : COLOR[worst],
                fillOpacity: 1,
                strokeColor: "#fff",
                strokeWeight: 2,
              },
            });
            m.addListener("click", () => (grp.length > 1 ? map.setZoom((map.getZoom() ?? 4) + 2) || map.panTo(m.getPosition()) : onPickRef.current(grp[0].node_id)));
            if (grp.length === 1) {
              m.addListener("mouseover", () => onHoverRef.current?.(grp[0].node_id));
              m.addListener("mouseout", () => onHoverRef.current?.(undefined));
            }
            return m;
          });
          for (const x of sitesRef.current) {
            const m = new g.maps.Marker({
              map,
              position: { lat: x.lat, lng: x.lng },
              title: translate(getLang(), "loc.siteLabel", { client: x.client_name, name: x.name }),
              icon: { path: g.maps.SymbolPath.CIRCLE, scale: 7, fillColor: SITE_COLOR, fillOpacity: 1, strokeColor: "#fff", strokeWeight: 2 },
            });
            m.addListener("click", () => onPickSiteRef.current?.(x.id));
            state.current.markers.push(m);
          }
        };
        map.addListener("idle", draw);
        const every = [...pinsRef.current, ...sitesRef.current];
        if (every.length) {
          const b = new g.maps.LatLngBounds();
          for (const p of every) b.extend({ lat: p.lat, lng: p.lng });
          if (every.length === 1) {
            map.setCenter(b.getCenter());
            map.setZoom(12);
          } else map.fitBounds(b, 40);
        }
        show(focusRef.current);
      })
      .catch((e: Error) => setErr(e.message));
    return () => {
      live = false;
    };
  }, [apiKey, load]);
  const pinsRef = useRef(pins);
  pinsRef.current = pins;
  const onPickRef = useRef(onPick);
  onPickRef.current = onPick;
  const onHoverRef = useRef(onHover);
  onHoverRef.current = onHover;
  const sitesRef = useRef(sites);
  sitesRef.current = sites;
  const onPickSiteRef = useRef(onPickSite);
  onPickSiteRef.current = onPickSite;
  useEffect(() => {
    const { g, map } = state.current;
    if (g && map) g.maps.event.trigger(map, "idle");
  }, [pins, sites]);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => show(focus), [focus?.lat, focus?.lng]);
  if (err) return <p className={card + " text-sm"}>{err}</p>;
  return <div ref={el} className="h-[400px] w-full rounded-lg" data-testid="google-map" />;
}

/** Google's US addresses end in ", USA"; the app's addresses don't. */
export const plainAddress = (a: string) => a.trim().replace(/,\s*(USA|United States)$/, "");

/** Shows what Google found for a place, to save with the pin or leave out (#419). */
export function FoundReview({
  current,
  found,
  busy,
  onSave,
  onPinOnly,
  onCancel,
}: {
  current: string;
  found: Found;
  busy: boolean;
  onSave: (name: string, address: string) => void;
  onPinOnly: () => void;
  onCancel: () => void;
}) {
  const { t } = useT();
  const [name, setName] = useState(found.name.trim() || current);
  const [address, setAddress] = useState(plainAddress(found.address));
  const [mine, setMine] = useState(false);
  const field = "mt-1 block w-full max-w-lg rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
  return (
    <form
      className={card + " space-y-3 text-sm"}
      aria-label={t("loc.foundTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim() && mine) onSave(name.trim(), address.trim());
      }}
    >
      <h2 className="text-base font-semibold">{t("loc.foundTitle")}</h2>
      <label className="block">
        {t("loc.foundName")}
        <input className={field} value={name} onChange={(e) => setName(e.target.value)} />
        <span className="text-xs text-slate-500">{t("loc.foundNow", { name: current })}</span>
      </label>
      <label className="block">
        {t("loc.foundAddress")}
        <input className={field} value={address} onChange={(e) => setAddress(e.target.value)} />
      </label>
      <div className="flex items-start gap-2 rounded-lg bg-slate-50 p-3 dark:bg-slate-900">
        <input id="loc-mine" type="checkbox" aria-describedby="loc-mine-note" className="mt-0.5 h-5 w-5" checked={mine} onChange={(e) => setMine(e.target.checked)} />
        <div>
          <label htmlFor="loc-mine" className="block font-semibold">
            {t("loc.ownerConfirm")}
          </label>
          <span id="loc-mine-note" className="block text-xs text-slate-500">
            {t("loc.ownerConfirmNote")}
          </span>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <button type="submit" disabled={busy || !name.trim() || !mine} className="h-11 rounded bg-teal-700 px-4 font-medium text-white disabled:opacity-50">
          {t("loc.foundSave")}
        </button>
        <button type="button" disabled={busy || !mine} className="h-11 rounded border border-slate-300 px-4 disabled:opacity-50 dark:border-slate-700" onClick={onPinOnly}>
          {t("loc.foundPinOnly")}
        </button>
        <button type="button" className="underline" onClick={onCancel}>
          {t("loc.cancel")}
        </button>
      </div>
    </form>
  );
}

/** The Google search on top of the map (#501). With a place being placed, it says which one. */
export function AddressSearch({
  load,
  label,
  placing,
  onFound,
  onDropPin,
  onTypeInstead,
}: {
  load: () => Promise<Google>;
  label?: string;
  placing?: string;
  onFound: (f: Found) => void;
  /** The map's ways out when nothing is found. */
  onDropPin?: () => void;
  /** Business setup's way out: type the name and address by hand (#545). */
  onTypeInstead?: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const search = useRef<ReturnType<typeof placesSearch>>(undefined);
  const asked = useRef(0);
  const [text, setText] = useState("");
  const [list, setList] = useState<Suggestion[]>([]);
  const [state, setState] = useState<"idle" | "busy" | "none" | "error">("idle");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const found = useRef(onFound);
  found.current = onFound;
  const { t } = useT();
  const q = text.trim();
  // Ask Google once typing pauses, and only from 3 characters, to stay well under the daily cap.
  useEffect(() => {
    if (q.length < 3) {
      asked.current++;
      setList([]);
      setState("idle");
      return;
    }
    const n = ++asked.current;
    const timer = setTimeout(async () => {
      setState("busy");
      try {
        search.current ??= placesSearch(await load());
        const got = await search.current.suggest(q);
        if (n !== asked.current) return;
        setList(got);
        setActive(0);
        setState(got.length ? "idle" : "none");
      } catch {
        if (n === asked.current) setState("error");
      }
    }, 300);
    return () => clearTimeout(timer);
  }, [q, load]);
  useEffect(() => {
    if (placing) input.current?.focus();
  }, [placing]);
  const choose = async (s: Suggestion) => {
    setOpen(false);
    try {
      const f = await s.pick();
      if (!f) return setState("none");
      setText(s.main);
      setList([]);
      found.current(f);
    } catch {
      setState("error");
    }
  };
  const showList = open && list.length > 0;
  return (
    <div className="relative max-w-2xl text-sm">
      <label htmlFor="loc-search" className="block font-medium">
        {placing ? t("loc.searchFor", { name: placing }) : (label ?? t("loc.search"))}
      </label>
      <input
        id="loc-search"
        ref={input}
        type="search"
        role="combobox"
        aria-expanded={showList}
        aria-controls="loc-search-list"
        aria-autocomplete="list"
        aria-activedescendant={showList ? `loc-opt-${active}` : undefined}
        autoComplete="off"
        placeholder={t("loc.searchHint")}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setOpen(true);
        }}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        onKeyDown={(e) => {
          if (!showList) return;
          if (e.key === "ArrowDown") setActive((a) => Math.min(a + 1, list.length - 1));
          else if (e.key === "ArrowUp") setActive((a) => Math.max(a - 1, 0));
          else if (e.key === "Enter") void choose(list[active]);
          else if (e.key === "Escape") setOpen(false);
          else return;
          e.preventDefault();
        }}
        className="mt-1 block h-11 w-full rounded-lg border border-slate-300 px-3 text-base shadow-sm dark:border-slate-700 dark:bg-slate-900"
      />
      {showList && (
        <div
          id="loc-search-list"
          role="listbox"
          aria-label={t("loc.search")}
          className="absolute z-10 mt-1 w-full overflow-hidden rounded-lg border border-slate-200 bg-white shadow-lg dark:border-slate-700 dark:bg-slate-900"
        >
          {list.map((s, i) => (
            // The input handles the keys (arrows, Enter, Escape) for this list.
            // oxlint-disable-next-line jsx-a11y/click-events-have-key-events
            <div
              key={s.id}
              id={`loc-opt-${i}`}
              role="option"
              tabIndex={-1}
              aria-selected={i === active}
              className={"cursor-pointer px-3 py-2" + (i === active ? " bg-teal-50 dark:bg-teal-950" : "")}
              onMouseDown={(e) => e.preventDefault()}
              onMouseEnter={() => setActive(i)}
              onClick={() => void choose(s)}
            >
              <span className="block font-medium">{s.main}</span>
              {s.secondary && <span className="block text-xs text-slate-500">{s.secondary}</span>}
            </div>
          ))}
        </div>
      )}
      <div aria-live="polite" className="mt-1 text-xs text-slate-600 dark:text-slate-400">
        {state === "busy" && t("loc.searching")}
        {(state === "none" || state === "error") && (
          <div className="mt-1 space-y-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-sm text-slate-800 dark:border-amber-900 dark:bg-amber-950 dark:text-slate-200">
            {state === "none" ? (
              <>
                <p className="font-semibold">{t("loc.noMatch", { text: q })}</p>
                <p>{t("loc.newOnGoogle")}</p>
              </>
            ) : (
              <p className="font-semibold">{t("loc.searchFailed")}</p>
            )}
            <div className="flex flex-wrap gap-2">
              {state === "none" && (
                <button
                  type="button"
                  className="h-11 rounded border border-slate-300 bg-white px-3 dark:border-slate-700 dark:bg-slate-900"
                  onClick={() => {
                    input.current?.focus();
                    input.current?.select();
                  }}
                >
                  {t("loc.tryAddress")}
                </button>
              )}
              {onDropPin && (
                <>
                  <button type="button" className="h-11 rounded border border-slate-300 bg-white px-3 dark:border-slate-700 dark:bg-slate-900" onClick={onDropPin}>
                    {placing ? t("loc.clickWhere", { name: placing }) : t("loc.dropPin")}
                  </button>
                  <Link to="/setup" className="flex h-11 items-center rounded border border-slate-300 bg-white px-3 no-underline dark:border-slate-700 dark:bg-slate-900">
                    {t("loc.addWithoutPin")}
                  </Link>
                </>
              )}
              {onTypeInstead && (
                <button type="button" className="h-11 rounded border border-slate-300 bg-white px-3 dark:border-slate-700 dark:bg-slate-900" onClick={onTypeInstead}>
                  {t("biz.typeInstead")}
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

/** After a search without Place or Move: which of my places is this? (#501) */
export function WhichPlace({ found, places, busy, onPick, onCancel }: { found?: Found; places: readonly Target[]; busy: boolean; onPick: (t: Target) => void; onCancel: () => void }) {
  const { t } = useT();
  const first = places.find((x) => x.unplaced) ?? places[0];
  const key = (x: Target) => `${x.kind}-${String(x.id)}`;
  const [pick, setPick] = useState(first ? key(first) : "");
  const chosen = places.find((x) => key(x) === pick);
  const nodes = places.filter((x) => x.kind === "node");
  const sites = places.filter((x) => x.kind === "site");
  const opt = (x: Target) => (
    <option key={key(x)} value={key(x)}>
      {x.unplaced ? t("loc.noPinYet", { name: x.name }) : x.name}
    </option>
  );
  return (
    <form
      className={card + " space-y-3 text-sm"}
      aria-label={t("loc.whichTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        if (chosen) onPick(chosen);
      }}
    >
      <h2 className="text-base font-semibold">{t("loc.whichTitle")}</h2>
      {found && (
        <p>
          <span className="font-medium">{found.name}</span>
          {found.address && <span className="block text-slate-500">{plainAddress(found.address)}</span>}
        </p>
      )}
      <label className="block">
        {t("loc.whichPlace")}
        <select className="mt-1 block h-11 w-full max-w-lg rounded border border-slate-300 px-2 dark:border-slate-700 dark:bg-slate-900" value={pick} onChange={(e) => setPick(e.target.value)}>
          {nodes.length > 0 && <optgroup label={t("loc.ourLocations")}>{nodes.map(opt)}</optgroup>}
          {sites.length > 0 && <optgroup label={t("loc.jobSites")}>{sites.map(opt)}</optgroup>}
        </select>
      </label>
      <div className="flex flex-wrap gap-2">
        <button type="submit" disabled={busy || !chosen} className="h-11 rounded bg-teal-700 px-4 font-medium text-white disabled:opacity-50">
          {t("loc.whichNext")}
        </button>
        <button type="button" className="h-11 px-2 underline" onClick={onCancel}>
          {t("loc.cancel")}
        </button>
      </div>
    </form>
  );
}

export function ManualPin({ onSet, onCancel }: { onSet: (at: Point) => void; onCancel: () => void }) {
  const [v, setV] = useState("");
  const [err, setErr] = useState<string>();
  const { t } = useT();
  return (
    <form
      className="flex flex-wrap items-end gap-2 text-sm"
      onSubmit={(e) => {
        e.preventDefault();
        const m = /^\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*$/.exec(v);
        const lat = Number(m?.[1]);
        const lng = Number(m?.[2]);
        if (!m || Math.abs(lat) > 90 || Math.abs(lng) > 180) return setErr(t("loc.badPoint"));
        onSet({ lat, lng });
      }}
    >
      <label>
        {t("loc.typePoint")}
        <input className="ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" placeholder="45.5152, -122.6784" value={v} onChange={(e) => setV(e.target.value)} />
      </label>
      <button type="submit" className="rounded border border-slate-300 px-3 py-1 dark:border-slate-700">
        {t("loc.setPin")}
      </button>
      <button type="button" className="underline" onClick={onCancel}>
        {t("loc.cancel")}
      </button>
      {err && <span className="w-full text-red-700">{err}</span>}
    </form>
  );
}

function ProviderSetting({ api, current }: { api: Pick<Api, "set_map_provider">; current: MapProviderKey }) {
  const qc = useQueryClient();
  const set = useMutation({ mutationFn: async (p: MapProviderKey) => ok(await api.set_map_provider(p)), onSuccess: () => qc.invalidateQueries({ queryKey: ["locations_map"] }) });
  const { t } = useT();
  return (
    <label className="block text-sm">
      {t("loc.map")}
      <select className="ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" value={current} onChange={(e) => set.mutate(e.target.value as MapProviderKey)}>
        <option value={MapProviderKey.Google}>{t("loc.google")}</option>
        <option value={MapProviderKey.Open}>{t("loc.open")}</option>
        <option value={MapProviderKey.Off}>{t("loc.off")}</option>
      </select>
    </label>
  );
}

/**
 * Each editable place's saved address as a point (#544): used to place pins
 * that are missing and to flag pins far from their address. Google only, and
 * only for people who can move pins.
 */
function useAddressPoints(load: (() => Promise<Google>) | undefined, pins: readonly MapPinView[]): ReadonlyMap<bigint, Point> {
  const [points, setPoints] = useState<ReadonlyMap<bigint, Point>>(new Map());
  const todo = pins
    .filter((p) => p.can_edit && p.address?.trim())
    .map((p) => `${String(p.node_id)}\u0000${p.address!.trim()}`)
    .slice(0, 25)
    .join("\u0001");
  const loadRef = useRef(load);
  loadRef.current = load;
  const on = !!load;
  useEffect(() => {
    if (!on || !todo) return;
    let live = true;
    (async () => {
      const g = await loadRef.current!();
      const out = new Map<bigint, Point>();
      for (const row of todo.split("\u0001")) {
        const [id, address] = row.split("\u0000");
        const at = await geocode(g, address).catch(() => undefined);
        if (at) out.set(BigInt(id), at);
      }
      if (live) setPoints(out);
    })().catch(() => {});
    return () => {
      live = false;
    };
  }, [on, todo]);
  return points;
}

/** "N places have an address but no pin": place them all from their addresses (#544). */
export function AutoPlace({ pins, points, onPlace }: { pins: readonly MapPinView[]; points: ReadonlyMap<bigint, Point>; onPlace: (id: bigint, at: Point) => Promise<unknown> }) {
  const { tn } = useT();
  const qc = useQueryClient();
  const ready = pins.filter((p) => p.can_edit && p.lat_e6 === undefined && points.has(p.node_id));
  // The places go in as the mutation's variables, not through the closure:
  // useMutation picks up a new mutationFn only in an effect after render, so a
  // click right as the button appears would place the earlier, empty list (#603).
  const all = useMutation({
    mutationFn: async (todo: readonly { id: bigint; at: Point }[]) => {
      for (const x of todo) await onPlace(x.id, x.at);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: ["locations_map"] }),
  });
  if (ready.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-teal-200 bg-teal-50 p-3 text-sm dark:border-teal-900 dark:bg-teal-950">
      <p>{tn("loc.autoPlace", ready.length)}</p>
      <button
        type="button"
        disabled={all.isPending}
        className="h-11 rounded bg-teal-700 px-4 font-semibold text-white disabled:opacity-50"
        onClick={() => all.mutate(ready.map((p) => ({ id: p.node_id, at: points.get(p.node_id)! })))}
      >
        {tn("loc.placeAll", ready.length)}
      </button>
      {all.isError && <p className="w-full text-red-700">{all.error.message}</p>}
    </div>
  );
}
