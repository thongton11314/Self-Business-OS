// Locations (#102; design doc "Locations map", decision 0020 #3, mockup board
// 3b): every office and location the viewer's grants reach, colored by health
// with the reason, on a Google map (once the owner connects a key) or the open
// map, with clusters when zoomed out and a side panel of the month's numbers.
// Admins place pins by address search or by clicking the map. With the map off
// or no key, no map script loads: the list still shows every place.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HealthKey, MapProviderKey, type MapPinView, type MapView } from "../bindings/organization/organization";
import { money } from "../books/money";
import { cluster, fitZoom, fromE6, project, toE6, unproject, type Point } from "./geo";
import { loadGoogleMaps, type Google } from "./google";
import { getLang, translate, useT, type MessageKey } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
export const COLOR: Record<HealthKey, string> = { [HealthKey.Green]: "#16a34a", [HealthKey.Amber]: "#d97706", [HealthKey.Red]: "#dc2626" };
const WORD_KEY: Record<HealthKey, MessageKey> = { [HealthKey.Green]: "home.health.green", [HealthKey.Amber]: "home.health.amber", [HealthKey.Red]: "home.health.red" };
const word = (h: HealthKey) => translate(getLang(), WORD_KEY[h]);
const pinLabel = (count: number, name: string, h: HealthKey) => (count > 1 ? translate(getLang(), "loc.places", { count }) : translate(getLang(), "home.placeLabel", { name, health: word(h) }));

type Placed = MapPinView & Point;
type MapApi = Pick<Api, "locations_map" | "set_map_pin" | "set_map_provider">;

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
  const [placing, setPlacing] = useState<bigint>();
  const { t, tn } = useT();
  const qc = useQueryClient();
  const pin = useMutation({
    mutationFn: async (a: { node: bigint; at: Point; search: boolean }) => ok(await api.set_map_pin(a.node, toE6(a.at.lat), toE6(a.at.lng), a.search)),
    onSuccess: () => {
      setPlacing(undefined);
      return qc.invalidateQueries({ queryKey: ["locations_map"] });
    },
  });
  const pins = placed(view.pins);
  const counts = { on: view.pins.filter((p) => p.health === HealthKey.Green).length, off: view.pins.filter((p) => p.health !== HealthKey.Green).length };
  const chosen = view.pins.find((p) => p.node_id === selected);
  const onMapClick = placing !== undefined ? (at: Point) => pin.mutate({ node: placing, at, search: false }) : undefined;
  const showMap = view.provider === MapProviderKey.Open || (view.provider === MapProviderKey.Google && view.google_key);
  return (
    <div className="space-y-4">
      <p className="text-sm text-slate-600 dark:text-slate-400">{tn("loc.counts", counts.off, { ok: counts.on })}</p>
      {view.provider === MapProviderKey.Google && !view.google_key && view.pins.length > 0 && (
        <p className={card + " text-sm"}>
          {t("loc.needKey")}{" "}
          <Link to="/admin/integrations" className="underline">
            {t("loc.integrations")}
          </Link>
          {getLang() === "vi" ? "" : " "}
          {t("loc.page")}
        </p>
      )}
      {placing !== undefined && <p className="text-sm font-medium">{t("loc.clickWhere", { name: view.pins.find((p) => p.node_id === placing)?.name ?? "" })}</p>}
      <div className="grid gap-4 lg:grid-cols-[1fr_18rem]">
        <div>
          {showMap && view.provider === MapProviderKey.Google && view.google_key && <GoogleMapView apiKey={view.google_key} load={load} pins={pins} onPick={setSelected} onMapClick={onMapClick} />}
          {showMap && view.provider === MapProviderKey.Open && <OpenMap pins={pins} onPick={setSelected} onMapClick={onMapClick} />}
          <PlaceList pins={view.pins} selected={selected} onPick={setSelected} onPlace={setPlacing} />
        </div>
        {chosen && <SidePanel p={chosen} />}
      </div>
      {placing !== undefined && view.provider === MapProviderKey.Google && view.google_key && (
        <AddressSearch load={() => load(view.google_key!)} onFound={(at) => pin.mutate({ node: placing, at, search: true })} />
      )}
      {placing !== undefined && <ManualPin onSet={(at) => pin.mutate({ node: placing, at, search: false })} onCancel={() => setPlacing(undefined)} />}
      {pin.isError && <p className="text-sm text-red-700">{pin.error.message}</p>}
      {view.can_configure && <ProviderSetting api={api} current={view.provider} />}
    </div>
  );
}

export function PlaceList({ pins, selected, onPick, onPlace }: { pins: readonly MapPinView[]; selected?: bigint; onPick: (id: bigint) => void; onPlace: (id: bigint) => void }) {
  const { t } = useT();
  if (pins.length === 0) return <p className={card}>{t("loc.none")}</p>;
  return (
    <ul className={card + " mt-3 divide-y divide-slate-200 dark:divide-slate-800"}>
      {pins.map((p) => (
        <li key={String(p.node_id)} aria-label={pinLabel(1, p.name, p.health)} className={"flex items-start justify-between gap-2 py-2" + (p.node_id === selected ? " font-medium" : "")}>
          <button type="button" className="text-left" onClick={() => onPick(p.node_id)}>
            <span className="mr-2 inline-block h-2.5 w-2.5 rounded-full" style={{ background: COLOR[p.health] }} />
            {p.name}
            {p.reason && <span className="block text-sm text-slate-500">{p.reason}</span>}
          </button>
          {p.can_edit && (
            <button type="button" className="shrink-0 text-xs underline" onClick={() => onPlace(p.node_id)}>
              {p.lat_e6 === undefined ? t("loc.place") : t("loc.move")}
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}

function SidePanel({ p }: { p: MapPinView }) {
  const pct = (bp?: bigint) => (bp === undefined ? "—" : `${(Number(bp) / 100).toFixed(1)}%`);
  const { t } = useT();
  return (
    <aside className={card + " space-y-2 text-sm"} aria-label={t("loc.details", { name: p.name })}>
      <h2 className="text-lg font-semibold">{p.name}</h2>
      {p.address && <p className="text-slate-500">{p.address}</p>}
      <p>
        <span className="mr-1 inline-block h-2.5 w-2.5 rounded-full" style={{ background: COLOR[p.health] }} />
        {p.reason ?? t("loc.onTrack")}
      </p>
      <dl className="grid grid-cols-2 gap-1">
        <dt className="text-slate-500">{t("loc.revenue")}</dt>
        <dd>{money(p.revenue_cents)}</dd>
        <dt className="text-slate-500">{t("loc.expenses")}</dt>
        <dd>{money(p.expense_cents)}</dd>
        <dt className="text-slate-500">{t("loc.margin")}</dt>
        <dd>{t("loc.marginLine", { margin: pct(p.margin_bp), target: pct(p.target_margin_bp) })}</dd>
      </dl>
      <Link to="/reports" className="underline">
        {t("loc.reports")}
      </Link>
    </aside>
  );
}

/** The open map: OpenStreetMap tiles with pins and clusters, drawn here. */
export function OpenMap({ pins, onPick, onMapClick }: { pins: readonly Placed[]; onPick: (id: bigint) => void; onMapClick?: (at: Point) => void }) {
  const W = 640;
  const H = 400;
  const fit = useMemo(() => fitZoom(pins, W, H), [pins]);
  const [zoom, setZoom] = useState(fit);
  const { t } = useT();
  useEffect(() => setZoom(fit), [fit]);
  const center = pins.length ? { lat: pins.reduce((a, p) => a + p.lat, 0) / pins.length, lng: pins.reduce((a, p) => a + p.lng, 0) / pins.length } : { lat: 39.5, lng: -98.35 };
  const c = project(center, zoom);
  const left = c.x - W / 2;
  const top = c.y - H / 2;
  const tiles = [];
  const max = 2 ** zoom;
  for (let tx = Math.floor(left / 256); tx <= Math.floor((left + W) / 256); tx++)
    for (let ty = Math.floor(top / 256); ty <= Math.floor((top + H) / 256); ty++)
      if (ty >= 0 && ty < max) tiles.push({ tx, ty, x: tx * 256 - left, y: ty * 256 - top, src: `https://tile.openstreetmap.org/${zoom}/${((tx % max) + max) % max}/${ty}.png` });
  return (
    <div className="relative overflow-hidden rounded-lg border border-slate-200 dark:border-slate-800" style={{ width: "100%", maxWidth: W, height: H }} data-testid="open-map">
      {/* Clicking the map places a pin; the address search beside it is the keyboard way to do the same. */}
      {/* oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions */}
      <div
        className="absolute inset-0"
        onClick={(e) => {
          if (!onMapClick) return;
          const r = e.currentTarget.getBoundingClientRect();
          onMapClick(unproject(left + e.clientX - r.left, top + e.clientY - r.top, zoom));
        }}
        style={{ cursor: onMapClick ? "crosshair" : "default" }}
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
            style={{ left: q.x - left, top: q.y - top, background: COLOR[worst], width: g.length > 1 ? 28 : 16, height: g.length > 1 ? 28 : 16 }}
            onClick={() => (g.length > 1 ? setZoom(Math.min(zoom + 2, 15)) : onPick(g[0].node_id))}
          >
            {g.length > 1 ? g.length : ""}
          </button>
        );
      })}
      <div className="absolute right-2 top-2 flex flex-col gap-1">
        <button type="button" aria-label={t("loc.zoomIn")} className="h-7 w-7 rounded bg-white text-slate-900 shadow" onClick={() => setZoom(Math.min(zoom + 1, 15))}>
          +
        </button>
        <button type="button" aria-label={t("loc.zoomOut")} className="h-7 w-7 rounded bg-white text-slate-900 shadow" onClick={() => setZoom(Math.max(zoom - 1, 2))}>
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
  pins,
  onPick,
  onMapClick,
}: {
  apiKey: string;
  load: (key: string) => Promise<Google>;
  pins: readonly Placed[];
  onPick: (id: bigint) => void;
  onMapClick?: (at: Point) => void;
}) {
  const el = useRef<HTMLDivElement>(null);
  const [err, setErr] = useState<string>();
  const state = useRef<{ g?: Google; map?: Google; markers: Google[] }>({ markers: [] });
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
              icon: { path: g.maps.SymbolPath.CIRCLE, scale: grp.length > 1 ? 14 : 8, fillColor: COLOR[worst], fillOpacity: 1, strokeColor: "#fff", strokeWeight: 2 },
            });
            m.addListener("click", () => (grp.length > 1 ? map.setZoom((map.getZoom() ?? 4) + 2) || map.panTo(m.getPosition()) : onPickRef.current(grp[0].node_id)));
            return m;
          });
        };
        map.addListener("idle", draw);
        if (pinsRef.current.length) {
          const b = new g.maps.LatLngBounds();
          for (const p of pinsRef.current) b.extend({ lat: p.lat, lng: p.lng });
          if (pinsRef.current.length === 1) {
            map.setCenter(b.getCenter());
            map.setZoom(12);
          } else map.fitBounds(b, 40);
        }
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
  useEffect(() => {
    const { g, map } = state.current;
    if (g && map) g.maps.event.trigger(map, "idle");
  }, [pins]);
  if (err) return <p className={card + " text-sm"}>{err}</p>;
  return <div ref={el} className="h-[400px] w-full rounded-lg" data-testid="google-map" />;
}

function AddressSearch({ load, onFound }: { load: () => Promise<Google>; onFound: (at: Point) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const [msg, setMsg] = useState<string>();
  const { t } = useT();
  useEffect(() => {
    let ac: Google;
    load().then((g) => {
      if (!input.current) return;
      ac = new g.maps.places.Autocomplete(input.current, { componentRestrictions: { country: "us" }, fields: ["geometry", "name", "formatted_address"] });
      ac.addListener("place_changed", () => {
        const loc = ac.getPlace()?.geometry?.location;
        if (loc) onFound({ lat: loc.lat(), lng: loc.lng() });
        else setMsg(translate(getLang(), "loc.pickSuggestion"));
      });
    });
  }, [load, onFound]);
  return (
    <label className="block text-sm">
      {t("loc.search")}
      <input ref={input} className="mt-1 block w-full max-w-lg rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" />
      {msg && <span className="text-xs text-slate-500">{msg}</span>}
    </label>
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
