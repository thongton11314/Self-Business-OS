import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState, type ReactNode } from "react";
import { vi } from "vitest";
import { HealthKey, MapProviderKey, type JobSiteView, type MapPinView, type MapView } from "../bindings/organization/organization";
import { cluster, fitZoom, project, unproject } from "./geo";
import { AutoPlace, LocationsBody, ManualPin, OpenMap, plainAddress } from "./LocationsPage";
import { loadVietnamese, setLanguage } from "../i18n";

function wrap(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const pin = (id: number, name: string, health: HealthKey, lat?: number, lng?: number): MapPinView => ({
  node_id: BigInt(id),
  company_id: 1n,
  name,
  health,
  reason: health === HealthKey.Red ? "Margin 10% is 10 points under the 20% target" : undefined,
  revenue_cents: 100_000n,
  expense_cents: 90_000n,
  margin_bp: 1_000n,
  target_margin_bp: 2_000n,
  lat_e6: lat === undefined ? undefined : BigInt(Math.round(lat * 1e6)),
  lng_e6: lng === undefined ? undefined : BigInt(Math.round(lng * 1e6)),
  can_edit: true,
  alerts: [],
});
const pins = [pin(5, "Portland", HealthKey.Red, 45.5152, -122.6784), pin(6, "Salem", HealthKey.Green, 44.9429, -123.0351), pin(7, "Bend", HealthKey.Green)];
const view = (provider: MapProviderKey, google_key?: string, sites: JobSiteView[] = []): MapView => ({ provider, google_key, pins, sites, can_configure: true });
const site = (id: number, client: string, name: string, week: boolean, lat?: number): JobSiteView => ({
  id: BigInt(id),
  client_id: 1n,
  client_name: client,
  name,
  address: `${id} Sample St`,
  lat_e6: lat === undefined ? undefined : BigInt(Math.round(lat * 1e6)),
  lng_e6: lat === undefined ? undefined : -122_670_000n,
  next_visit_on: week ? "2026-12-17" : undefined,
  next_visit_note: week ? "Cleaning 9:00" : "",
  this_week: week,
  nearest_name: lat === undefined ? undefined : "Portland",
  nearest_m: lat === undefined ? undefined : 3_380n,
  can_edit: true,
});
const sites = [site(1, "Harbor Dental", "Main office", true, 45.52), site(2, "Lakeview HOA", "Clubhouse", false)];

test("with the map off, no Google script loads and the list still shows every place", async () => {
  const load = vi.fn(async () => ({}));
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Off)} load={load} />);
  expect(await screen.findByRole("listitem", { name: "Portland, in trouble" })).toHaveTextContent("10 points under");
  expect(screen.getByText("2 on track · 1 needs attention")).toBeInTheDocument();
  expect(load).not.toHaveBeenCalled();
  expect(document.querySelector('script[src*="maps.googleapis.com"]')).toBeNull();
  expect(screen.queryByTestId("open-map")).toBeNull();
});

test("Google without a key shows the open map with pins, says how to connect it, and loads no Google script", async () => {
  const load = vi.fn(async () => ({}));
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google)} load={load} />);
  expect(await screen.findByText(/connects a Google Maps key/)).toBeInTheDocument();
  expect(screen.getByTestId("open-map").querySelectorAll("img").length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Portland, in trouble" })).toBeInTheDocument();
  expect(load).not.toHaveBeenCalled();
});

test("Google with a key loads the map with that key", async () => {
  const load = vi.fn(() => new Promise<never>(() => {}));
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google, "AIzaKey")} load={load} />);
  await waitFor(() => expect(load).toHaveBeenCalledWith("AIzaKey"));
});

test("the open map draws pins, opens the side panel and places a missing pin by click", async () => {
  const set_map_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_map_pin } as never} view={view(MapProviderKey.Open)} load={vi.fn()} />);
  const map = await screen.findByTestId("open-map");
  expect(map.querySelectorAll("img").length).toBeGreaterThan(0);
  expect(map.querySelector("img")!.getAttribute("src")).toMatch(/^https:\/\/tile\.openstreetmap\.org\//);
  fireEvent.click(screen.getByRole("button", { name: "Portland, in trouble" }));
  expect(await screen.findByRole("complementary", { name: "Portland details" })).toHaveTextContent("$1,000.00");
  fireEvent.click(screen.getByRole("button", { name: "Place on map" }));
  fireEvent.click(map.firstElementChild!, { clientX: 10, clientY: 10 });
  await waitFor(() => expect(set_map_pin).toHaveBeenCalledWith(7n, expect.any(BigInt), expect.any(BigInt), false));
});

test("pointing at a pin shows today there, ranked for the owner, and a click keeps it with directions (#549)", async () => {
  const place_today = vi.fn(async (id: bigint) => ({
    __kind__: "Ok" as const,
    Ok: {
      node_id: id,
      day: "2026-12-15",
      sales_cents: 124_000n,
      usual_sales_cents: 151_000n,
      on_now: 1,
      scheduled_now: 2,
      not_in: ["Mai"],
      labor_cents: 42_160n,
      month_labor_bp: 2_900n,
    },
  }));
  const withAlert = {
    ...view(MapProviderKey.Open),
    pins: pins.map((p) => (p.node_id === 5n ? { ...p, alerts: [{ text: "Portland is 18% over budget on Supplies", path: "/plans?tab=actual" }] } : p)),
  };
  wrap(<LocationsBody api={{ place_today } as never} view={withAlert} load={vi.fn()} />);
  const dot = await screen.findByRole("button", { name: "Portland, in trouble" });
  fireEvent.mouseEnter(dot);
  const peek = await screen.findByRole("status", { name: "Today at Portland" });
  await waitFor(() => expect(peek).toHaveTextContent("$1,240.00"));
  expect(peek).toHaveTextContent("A usual Tuesday: $1,510.00");
  expect(peek).toHaveTextContent("1 of 2 scheduled");
  expect(peek).toHaveTextContent("Not in yet: Mai");
  expect(peek).toHaveTextContent("Needs you here (1)");
  expect(peek).toHaveTextContent("34% of sales");
  expect(peek).toHaveTextContent("This month: 29%");
  // Sales come before staff, staff before what needs you, labor last.
  const text = peek.textContent!;
  expect(text.indexOf("Today so far")).toBeLessThan(text.indexOf("On now"));
  expect(text.indexOf("On now")).toBeLessThan(text.indexOf("Needs you here"));
  expect(text.indexOf("Needs you here")).toBeLessThan(text.indexOf("Labor today"));
  expect(place_today).toHaveBeenCalledWith(5n);
  fireEvent.mouseLeave(dot);
  await waitFor(() => expect(screen.queryByRole("status", { name: "Today at Portland" })).toBeNull());
  fireEvent.click(dot);
  const panel = await screen.findByRole("complementary", { name: "Portland details" });
  await waitFor(() => expect(panel).toHaveTextContent("$1,240.00"));
  expect(screen.getByRole("link", { name: "Portland is 18% over budget on Supplies" })).toHaveAttribute("href", "/plans?tab=actual");
  expect(screen.getByRole("link", { name: "Directions" }).getAttribute("href")).toBe("https://www.google.com/maps/dir/?api=1&destination=45.515200,-122.678400");
  // One read per place, kept for a minute.
  expect(place_today).toHaveBeenCalledTimes(1);
});

test("parts the viewer can't see or that have no data are left out of the card", async () => {
  const place_today = vi.fn(async (id: bigint) => ({
    __kind__: "Ok" as const,
    Ok: {
      node_id: id,
      day: "2026-12-15",
      sales_cents: undefined,
      usual_sales_cents: undefined,
      on_now: undefined,
      scheduled_now: undefined,
      not_in: [],
      labor_cents: undefined,
      month_labor_bp: undefined,
    },
  }));
  wrap(<LocationsBody api={{ place_today } as never} view={view(MapProviderKey.Open)} load={vi.fn()} />);
  fireEvent.mouseEnter(await screen.findByRole("button", { name: "Salem, on track" }));
  const peek = await screen.findByRole("status", { name: "Today at Salem" });
  await waitFor(() => expect(peek).toHaveTextContent("Nothing to show for today yet"));
  expect(peek).not.toHaveTextContent("Today so far");
  expect(peek).not.toHaveTextContent("$0.00");
});

test("a typed point is checked before it is used", async () => {
  const onSet = vi.fn();
  render(<ManualPin onSet={onSet} onCancel={() => {}} />);
  fireEvent.change(screen.getByLabelText("Or type the point"), { target: { value: "95, 10" } });
  fireEvent.click(screen.getByRole("button", { name: "Set pin" }));
  expect(screen.getByText(/Type latitude, longitude/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Or type the point"), { target: { value: "45.5152, -122.6784" } });
  fireEvent.click(screen.getByRole("button", { name: "Set pin" }));
  expect(onSet).toHaveBeenCalledWith({ lat: 45.5152, lng: -122.6784 });
});

test("map math round-trips and nearby pins cluster when zoomed out", () => {
  const p = { lat: 45.5152, lng: -122.6784 };
  const q = project(p, 10);
  const back = unproject(q.x, q.y, 10);
  expect(back.lat).toBeCloseTo(p.lat, 5);
  expect(back.lng).toBeCloseTo(p.lng, 5);
  const two = [p, { lat: 44.9429, lng: -123.0351 }];
  expect(cluster(two, 4)).toHaveLength(1);
  expect(cluster(two, 10)).toHaveLength(2);
  expect(fitZoom(two, 640, 400)).toBeGreaterThan(5);
});

test("in Vietnamese, the manual pin form reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    render(<ManualPin onSet={() => {}} onCancel={() => {}} />);
    expect(screen.getByRole("button", { name: "Đặt ghim" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

test("job sites show beside our locations, filter by chip, and place a pin by click", async () => {
  const set_client_site_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_client_site_pin } as never} view={view(MapProviderKey.Open, undefined, sites)} load={vi.fn()} />);
  const map = await screen.findByTestId("open-map");
  expect(screen.getByRole("button", { name: "Harbor Dental, job site Main office" })).toBeInTheDocument();
  const list = screen.getByRole("region", { name: "Job sites (2)" });
  expect(list).toHaveTextContent("Next visit 2026-12-17 Cleaning 9:00 · nearest: Portland 2.1 mi");
  expect(list).toHaveTextContent("No visit scheduled");
  fireEvent.click(screen.getByRole("button", { name: "Scheduled this week" }));
  expect(screen.getByRole("region", { name: "Job sites (1)" })).not.toHaveTextContent("Lakeview");
  fireEvent.click(screen.getByRole("button", { name: "Scheduled this week" }));
  fireEvent.click(screen.getByRole("button", { name: "Our locations" }));
  expect(screen.queryByRole("listitem", { name: "Portland, in trouble" })).toBeNull();
  fireEvent.click(screen.getAllByRole("button", { name: "Place on map" })[0]);
  expect(screen.getByText(/Click the map where Lakeview HOA · Clubhouse/)).toBeInTheDocument();
  fireEvent.click(map.firstElementChild!, { clientX: 10, clientY: 10 });
  await waitFor(() => expect(set_client_site_pin).toHaveBeenCalledWith(2n, expect.any(BigInt), expect.any(BigInt), false));
});

test("with no job sites, the chips stay hidden", async () => {
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Off)} load={vi.fn()} />);
  await screen.findByRole("listitem", { name: "Portland, in trouble" });
  expect(screen.queryByRole("group", { name: "Show on map" })).toBeNull();
});

/** A stand-in for the Google Maps script: a map that does nothing and Places API (New) search. */
function fakeGoogle(place: unknown, opts: { none?: boolean; fail?: boolean; geo?: Record<string, { lat: number; lng: number }> } = {}) {
  const geo = opts.geo ?? {};
  const obj = () => ({ addListener: () => ({ remove() {} }), setMap() {}, fitBounds() {}, getZoom: () => 4, panTo() {}, setCenter() {}, setZoom() {}, extend() {}, isEmpty: () => true });
  const fetchFields = vi.fn(async () => {});
  const fetchSuggestions = vi.fn(async (req: { input: string }) => {
    void req;
    if (opts.fail) throw new Error("refused");
    if (opts.none) return { suggestions: [] };
    return {
      suggestions: [
        { placePrediction: { placeId: "p1", mainText: "The One Nail Bar", secondaryText: "123 Main St, Providence, RI", toPlace: () => ({ ...(place as object), fetchFields }) } },
        { placePrediction: { placeId: "p2", mainText: "Other Nails", secondaryText: "9 Elm St, Providence, RI", toPlace: () => ({ fetchFields }) } },
      ],
    };
  });
  const g = {
    maps: {
      Map: function () {
        return obj();
      },
      Marker: function () {
        return obj();
      },
      LatLngBounds: function () {
        return obj();
      },
      SymbolPath: { CIRCLE: 0 },
      event: { trigger() {}, addListener: () => ({ remove() {} }) },
      Geocoder: function () {
        return { geocode: async ({ address }: { address: string }) => ({ results: geo[address] ? [{ geometry: { location: { lat: () => geo[address].lat, lng: () => geo[address].lng } } }] : [] }) };
      },
      places: {
        AutocompleteSessionToken: function () {
          return {};
        },
        AutocompleteSuggestion: { fetchAutocompleteSuggestions: fetchSuggestions },
      },
    },
  };
  /** Types a search and picks the first suggestion. */
  const pick = async () => {
    fireEvent.change(await screen.findByRole("combobox", { name: /^Search for/ }), { target: { value: "one nail" } });
    fireEvent.click(await screen.findByRole("option", { name: /The One Nail Bar/ }));
  };
  return { g, pick, fetchSuggestions, fetchFields };
}

const found = { displayName: "The One Nail Bar", formattedAddress: "123 Main St, Providence, RI 02903, USA", location: { lat: () => 41.82, lng: () => -71.41 } };

test("picking a Google result offers its name and address, and Save sets the pin, name and address", async () => {
  const { g, pick } = fakeGoogle(found);
  const set_map_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const update_node = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const confirm_place_owner = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_map_pin, update_node, confirm_place_owner } as never} view={view(MapProviderKey.Google, "AIzaKey")} load={async () => g} />);
  fireEvent.click((await screen.findAllByRole("button", { name: "Place on map" }))[0]);
  await screen.findByText("Search for where Bend is");
  await pick();
  const form = await screen.findByRole("form", { name: "Found on Google" });
  expect(screen.getByRole("button", { name: "Save pin, name and address" })).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: /I own or run this business/ }));
  expect(screen.getByLabelText(/^Name/)).toHaveValue("The One Nail Bar");
  expect(screen.getByLabelText("Street address")).toHaveValue("123 Main St, Providence, RI 02903");
  expect(form).toHaveTextContent("Now: Bend");
  fireEvent.click(screen.getByRole("button", { name: "Save pin, name and address" }));
  await waitFor(() => expect(update_node).toHaveBeenCalledWith(7n, { name: "The One Nail Bar", address: "123 Main St, Providence, RI 02903" }));
  expect(set_map_pin).toHaveBeenCalledWith(7n, 41_820_000n, -71_410_000n, true);
  await waitFor(() => expect(confirm_place_owner).toHaveBeenCalledWith(7n, "p1"));
  await waitFor(() => expect(screen.queryByRole("form", { name: "Found on Google" })).toBeNull());
});

test("Pin only keeps the name and address, and an empty name can't be saved", async () => {
  const { g, pick } = fakeGoogle(found);
  const set_map_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const update_node = vi.fn();
  const confirm_place_owner = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_map_pin, update_node, confirm_place_owner } as never} view={view(MapProviderKey.Google, "AIzaKey")} load={async () => g} />);
  fireEvent.click((await screen.findAllByRole("button", { name: "Place on map" }))[0]);
  await screen.findByText("Search for where Bend is");
  await pick();
  fireEvent.change(await screen.findByLabelText(/^Name/), { target: { value: " " } });
  fireEvent.click(screen.getByRole("checkbox", { name: /I own or run this business/ }));
  expect(screen.getByRole("button", { name: "Save pin, name and address" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Pin only" }));
  await waitFor(() => expect(set_map_pin).toHaveBeenCalledWith(7n, 41_820_000n, -71_410_000n, true));
  await waitFor(() => expect(confirm_place_owner).toHaveBeenCalledWith(7n, "p1"));
  expect(update_node).not.toHaveBeenCalled();
});

test("Google's country suffix is dropped from addresses", () => {
  expect(plainAddress("1 A St, Bend, OR 97701, USA")).toBe("1 A St, Bend, OR 97701");
  expect(plainAddress("1 A St, Bend, OR 97701")).toBe("1 A St, Bend, OR 97701");
});

test("the Google search sits on top of the map without pressing Place, and a pick asks which place it is", async () => {
  const { g, pick } = fakeGoogle(found);
  const set_map_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const update_node = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const confirm_place_owner = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_map_pin, update_node, confirm_place_owner } as never} view={view(MapProviderKey.Google, "AIzaKey", sites)} load={async () => g} />);
  expect(await screen.findByRole("combobox", { name: "Search for the business or address" })).toBeInTheDocument();
  await pick();
  const which = await screen.findByRole("form", { name: "Which place is this?" });
  expect(which).toHaveTextContent("123 Main St, Providence, RI 02903");
  const select = screen.getByLabelText("Put the pin on");
  expect(select).toHaveValue("node-7");
  expect(screen.getByRole("option", { name: "Bend (no pin yet)" })).toBeInTheDocument();
  // B2C first: the search offers our own places, not client job sites.
  expect(screen.queryByRole("option", { name: "Harbor Dental · Main office" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect(await screen.findByRole("form", { name: "Found on Google" })).toHaveTextContent("Now: Bend");
  fireEvent.click(screen.getByRole("checkbox", { name: /I own or run this business/ }));
  fireEvent.click(screen.getByRole("button", { name: "Pin only" }));
  await waitFor(() => expect(set_map_pin).toHaveBeenCalledWith(7n, 41_820_000n, -71_410_000n, true));
});

test("a client job site is placed by search from its own list", async () => {
  const { g, pick } = fakeGoogle(found);
  const set_client_site_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<LocationsBody api={{ set_client_site_pin } as never} view={view(MapProviderKey.Google, "AIzaKey", sites)} load={async () => g} />);
  const places = await screen.findAllByRole("button", { name: "Place on map" });
  fireEvent.click(places[places.length - 1]);
  await screen.findByText("Search for where Lakeview HOA · Clubhouse is");
  await pick();
  await waitFor(() => expect(set_client_site_pin).toHaveBeenCalledWith(2n, 41_820_000n, -71_410_000n, true));
});

test("people who can't edit any place get no search box", async () => {
  const { g } = fakeGoogle(found);
  const ro = { ...view(MapProviderKey.Google, "AIzaKey"), pins: pins.map((p) => ({ ...p, can_edit: false })), can_configure: false };
  wrap(<LocationsBody api={{} as never} view={ro} load={async () => g} />);
  await screen.findByRole("listitem", { name: "Portland, in trouble" });
  expect(screen.queryByRole("combobox", { name: /^Search for/ })).toBeNull();
});

test("the open map drags, and a drag doesn't place a pin", async () => {
  const onMapClick = vi.fn();
  const placedPins = pins.slice(0, 1).map((p) => ({ ...p, lat: 45.5152, lng: -122.6784 }));
  render(<OpenMap pins={placedPins} onPick={() => {}} onMapClick={onMapClick} />);
  const map = screen.getByTestId("open-map");
  const pinAt = () => screen.getByRole("button", { name: "Portland, in trouble" }).style.left;
  const before = pinAt();
  const layer = map.firstElementChild!;
  fireEvent.pointerDown(layer, { clientX: 100, clientY: 100, pointerId: 1 });
  fireEvent.pointerMove(layer, { clientX: 160, clientY: 120, pointerId: 1 });
  fireEvent.pointerUp(layer, { clientX: 160, clientY: 120, pointerId: 1 });
  fireEvent.click(layer, { clientX: 160, clientY: 120 });
  expect(pinAt()).not.toBe(before);
  expect(parseFloat(pinAt()) - parseFloat(before)).toBeCloseTo(60, 0);
  expect(onMapClick).not.toHaveBeenCalled();
  fireEvent.click(layer, { clientX: 10, clientY: 10 });
  expect(onMapClick).toHaveBeenCalledTimes(1);
});

test("pressing a cluster zooms in centred on it", () => {
  const far = [pin(5, "Portland", HealthKey.Red), pin(6, "Gresham", HealthKey.Green), pin(8, "Miami", HealthKey.Green)].map((p, i) => ({
    ...p,
    lat: [45.5152, 45.4987, 25.76][i],
    lng: [-122.6784, -122.431, -80.19][i],
  }));
  render(<OpenMap pins={far} onPick={() => {}} />);
  const group = () => screen.queryByRole("button", { name: "2 places" }) ?? screen.getByRole("button", { name: "Portland, in trouble" });
  expect(Math.abs(parseFloat(group().style.left) - 320)).toBeGreaterThan(100);
  fireEvent.click(screen.getByRole("button", { name: "2 places" }));
  expect(Math.abs(parseFloat(group().style.left) - 320)).toBeLessThan(40);
});

test("Google search lists businesses from 3 characters, and a pick asks only for name, address and location", async () => {
  const { g, fetchSuggestions, fetchFields } = fakeGoogle(found);
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google, "AIzaKey")} load={async () => g} />);
  const box = await screen.findByRole("combobox", { name: "Search for the business or address" });
  fireEvent.change(box, { target: { value: "on" } });
  await new Promise((r) => setTimeout(r, 400));
  expect(fetchSuggestions).not.toHaveBeenCalled();
  fireEvent.change(box, { target: { value: "one nail" } });
  expect(await screen.findByRole("option", { name: /Other Nails/ })).toBeInTheDocument();
  expect(fetchSuggestions).toHaveBeenCalledWith(expect.objectContaining({ input: "one nail", includedRegionCodes: ["us"] }));
  fireEvent.keyDown(box, { key: "Enter" });
  await screen.findByRole("form", { name: "Which place is this?" });
  expect(fetchFields).toHaveBeenCalledWith({ fields: ["displayName", "formattedAddress", "location"] });
});

test("when Google finds nothing, the search says so and offers other ways", async () => {
  const { g } = fakeGoogle(found, { none: true });
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google, "AIzaKey")} load={async () => g} />);
  fireEvent.change(await screen.findByRole("combobox", { name: /^Search for/ }), { target: { value: "zzz no such place" } });
  expect(await screen.findByText("No business or address found for “zzz no such place”.")).toBeInTheDocument();
  expect(screen.getByText(/New businesses can take a few weeks/)).toBeInTheDocument();
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(screen.getByRole("button", { name: "Search the street address" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Add it without a pin" })).toHaveAttribute("href", "/setup");
  fireEvent.click(screen.getByRole("button", { name: "Drop the pin on the map" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continue" }));
  expect((await screen.findAllByText("Click the map where Bend is.")).length).toBeGreaterThan(0);
});

test("when Google refuses, a plain message shows and the map click still works", async () => {
  const { g } = fakeGoogle(found, { fail: true });
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google, "AIzaKey")} load={async () => g} />);
  fireEvent.change(await screen.findByRole("combobox", { name: /^Search for/ }), { target: { value: "one nail" } });
  expect(await screen.findByText(/Google search isn't answering right now/)).toBeInTheDocument();
});

test("places with an address but no pin are placed from their addresses, and a pin far from its address is flagged", async () => {
  const { g } = fakeGoogle(found, {
    geo: { "1 Bond St, Bend, OR": { lat: 44.05, lng: -121.31 }, "1 Main St, Portland, OR": { lat: 45.52, lng: -122.68 }, "9 Far Rd, Salem, OR": { lat: 44.0, lng: -120.0 } },
  });
  const set_map_pin = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const withAddresses = {
    ...view(MapProviderKey.Google, "AIzaKey"),
    pins: [
      { ...pins[0], address: "1 Main St, Portland, OR" },
      { ...pins[1], address: "9 Far Rd, Salem, OR" },
      { ...pins[2], address: "1 Bond St, Bend, OR" },
    ],
  };
  wrap(<LocationsBody api={{ set_map_pin } as never} view={withAddresses} load={async () => g} />);
  expect(await screen.findByText("1 place has an address but no pin. Put it on the map from its address?")).toBeInTheDocument();
  const salem = screen.getByRole("listitem", { name: "Salem, on track" });
  expect(salem).toHaveTextContent("Pin is far from its address (9 Far Rd, Salem, OR)");
  expect(screen.getByRole("listitem", { name: "Portland, in trouble" })).not.toHaveTextContent("far from its address");
  fireEvent.click(screen.getByRole("button", { name: "Place it" }));
  await waitFor(() => expect(set_map_pin).toHaveBeenCalledWith(7n, 44_050_000n, -121_310_000n, true));
  fireEvent.click(screen.getByRole("button", { name: "Move to the address" }));
  await waitFor(() => expect(set_map_pin).toHaveBeenCalledWith(6n, 44_000_000n, -120_000_000n, true));
});

// #603: the addresses arrive after the banner has mounted, and a click can land
// as the "Place it" button appears, before React runs its effects (a busy CI
// machine). The places it saves must be the ones on screen, not the empty list
// from before. The click goes in from a DOM observer, the earliest moment a
// person or a test could press it.
test("Place it saves the places on screen even when pressed the moment it appears", async () => {
  const onPlace = vi.fn(async () => null);
  let showPoints: (m: ReadonlyMap<bigint, { lat: number; lng: number }>) => void = () => {};
  function Banner() {
    const [points, setPoints] = useState<ReadonlyMap<bigint, { lat: number; lng: number }>>(new Map());
    showPoints = setPoints;
    return <AutoPlace pins={[pins[2]]} points={points} onPlace={onPlace} />;
  }
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Banner />
    </QueryClientProvider>,
  );
  const env = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const before = env.IS_REACT_ACT_ENVIRONMENT;
  // Outside act, as the address lookup is: React renders on its own schedule.
  env.IS_REACT_ACT_ENVIRONMENT = false;
  const press = new MutationObserver(() => {
    const b = [...document.querySelectorAll("button")].find((x) => x.textContent === "Place it");
    if (b) {
      press.disconnect();
      b.click();
    }
  });
  try {
    press.observe(document.body, { childList: true, subtree: true });
    setTimeout(() => showPoints(new Map([[7n, { lat: 44.05, lng: -121.31 }]])), 0);
    await waitFor(() => expect(onPlace).toHaveBeenCalledWith(7n, { lat: 44.05, lng: -121.31 }));
  } finally {
    press.disconnect();
    env.IS_REACT_ACT_ENVIRONMENT = before;
  }
});
