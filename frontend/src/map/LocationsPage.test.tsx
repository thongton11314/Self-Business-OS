import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { HealthKey, MapProviderKey, type JobSiteView, type MapPinView, type MapView } from "../bindings/organization/organization";
import { cluster, fitZoom, project, unproject } from "./geo";
import { LocationsBody, ManualPin } from "./LocationsPage";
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

test("Google without a key shows how to connect it and loads nothing", async () => {
  const load = vi.fn(async () => ({}));
  wrap(<LocationsBody api={{} as never} view={view(MapProviderKey.Google)} load={load} />);
  expect(await screen.findByText(/connects a Google Maps key/)).toBeInTheDocument();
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
