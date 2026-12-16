import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { AlertKindKey, HealthKey, type HomeView } from "../bindings/organization/organization";
import { NeedsYouList } from "./OwnerBoard";

vi.mock("../auth/auth", () => ({ useAuth: () => ({ api: undefined, principal: "p" }) }));

function withRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const alert = (text: string) => ({ kind: AlertKindKey.OverdueClient, level: HealthKey.Amber, text, path: "/bills?tab=invoices" });

test("with only alerts waiting, the card names them instead of saying nothing waits", async () => {
  const home: HomeView = { today: "2026-12-16", needs_you: [], alerts: [alert("one"), alert("two")], places: [], coming_up: [] };
  withRouter(<NeedsYouList home={home} />);
  const card = await screen.findByRole("region", { name: "Needs you" });
  expect(card).toHaveTextContent("Needs you 2");
  expect(screen.queryByText("Nothing is waiting for you.")).toBeNull();
  expect(screen.getAllByRole("link", { name: "2 alerts" })[0]).toHaveAttribute("href", "#alerts");
});

test("with nothing waiting, the badge is 0 and the card says so", async () => {
  const home: HomeView = { today: "2026-12-16", needs_you: [], alerts: [], places: [], coming_up: [] };
  withRouter(<NeedsYouList home={home} />);
  expect(await screen.findByText("Nothing is waiting for you.")).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Needs you" })).toHaveTextContent("Needs you 0");
});
