import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { HealthKey, MapProviderKey, type MapPinView, type MapView } from "../bindings/organization/organization";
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
const view = (provider: MapProviderKey, google_key?: string): MapView => ({ provider, google_key, pins, can_configure: true });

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
