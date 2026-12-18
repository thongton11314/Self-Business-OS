import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AlertKindKey, HealthKey, NodeKindKey, RoleKey, WaitingKindKey, WorkStyleKey, type HomeView, type NodeView, type TeamView } from "../bindings/organization/organization";
import { change, HomeBody, Targets } from "./HomePage";
import { loadVietnamese, setLanguage } from "../i18n";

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

const empty: HomeView = { today: "2026-12-11", needs_you: [], alerts: [], places: [], coming_up: [] };

test("comparisons are sentences", () => {
  expect(change(41_280_000n, 39_650_000n, "week")).toBe("up 4.1% on last week");
  expect(change(90n, 100n, "month")).toBe("down 10.0% on last month");
  expect(change(90n, undefined, "month")).toBe("");
});

test("a location 10 points under target shows a red dot with the reason", async () => {
  withRouter(
    <HomeBody
      roles={[RoleKey.Owner]}
      home={{
        ...empty,
        cash: { total_cents: 41_280_000n, week_ago_cents: 39_650_000n, companies: 1 },
        places: [
          {
            unit_id: 5n,
            company_id: 2n,
            name: "Portland",
            revenue_cents: 100_000n,
            expense_cents: 90_000n,
            labor_cents: 60_000n,
            margin_bp: 1_000n,
            target_margin_bp: 2_000n,
            health: HealthKey.Red,
            reason: "Margin 10% is 10 points under the 20% target",
          },
        ],
      }}
    />,
  );
  const row = await screen.findByRole("listitem", { name: "Portland, in trouble" });
  expect(row).toHaveTextContent("Margin 10% is 10 points under the 20% target");
  expect(row).toHaveTextContent("margin 10% (target 20%)");
  expect(screen.getByText("$412,800.00")).toBeInTheDocument();
  expect(screen.getByText("up 4.1% on last week")).toBeInTheDocument();
  expect(screen.getByText("0 on track · 1 needs attention")).toBeInTheDocument();
});

test("needs you links each kind and shows three alerts until asked for more", async () => {
  const alert = (text: string) => ({ kind: AlertKindKey.OverdueClient, level: HealthKey.Amber, text, path: "/bills?tab=invoices" });
  withRouter(
    <HomeBody
      roles={[RoleKey.LocationManager]}
      home={{
        ...empty,
        clocked_in: 4,
        needs_you: [
          { kind: WaitingKindKey.Claims, count: 2, oldest_at_ns: 1n },
          { kind: WaitingKindKey.Timesheets, count: 1, oldest_at_ns: 1n },
        ],
        alerts: ["one", "two", "three", "four"].map(alert),
      }}
    />,
  );
  expect(await screen.findByRole("link", { name: "2 expense claims" })).toHaveAttribute("href", "/expenses");
  expect(screen.getByRole("link", { name: "1 timesheet" })).toHaveAttribute("href", "/time");
  // The summary opens Tasks and the alerts; each alert opens where it is acted on (#365).
  expect(screen.getByRole("link", { name: "3 approvals" })).toHaveAttribute("href", "/home/needs-you");
  expect(screen.getByRole("link", { name: "4 alerts" })).toHaveAttribute("href", "#alerts");
  expect(screen.getByRole("link", { name: "one" })).toHaveAttribute("href", "/bills?tab=invoices");
  expect(screen.queryByText("four")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show all 4" }));
  expect(screen.getByText("four")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "4 clocked in now" })).toBeInTheDocument();
});

test("staff get their shortcuts and no money", async () => {
  withRouter(<HomeBody roles={[RoleKey.Staff]} home={empty} />);
  expect(await screen.findByRole("link", { name: "Clock in or out" })).toHaveAttribute("href", "/time");
  expect(screen.getByRole("link", { name: "Claim an expense" })).toBeInTheDocument();
  expect(screen.getByText("Nothing is waiting for you.")).toBeInTheDocument();
  expect(screen.queryByText("Cash on hand")).toBeNull();
});

test("the owner sets a company's margin target and cash floor", async () => {
  const set = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const api = { home_targets: async () => ({ __kind__: "Ok" as const, Ok: [] }), set_home_target: set };
  const nodes = [{ id: 2n, kind: NodeKindKey.LegalEntity, name: "Company A", archived: false } as NodeView];
  withRouter(<Targets api={api as never} nodes={nodes} />);
  fireEvent.change(await screen.findByLabelText("Margin target (%)"), { target: { value: "20" } });
  fireEvent.change(screen.getByLabelText("Cash floor ($)"), { target: { value: "50,000" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith({ node_id: 2n, target_margin_bp: 2000n, cash_floor_cents: 5_000_000n }));
});

test("in Vietnamese, Home reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    expect(change(110n, 100n, "week")).toBe("tăng 10.0% so với tuần trước");
    withRouter(<HomeBody home={empty} roles={[RoleKey.Staff]} />);
    expect(await screen.findByText("Không có việc gì đang chờ bạn.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Chấm công vào hoặc ra" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

test("a remote business sees its team by state and no location health", async () => {
  const home: HomeView = {
    ...empty,
    places: [
      {
        unit_id: 3n,
        company_id: 2n,
        name: "Mailing address",
        revenue_cents: 100_000n,
        expense_cents: 50_000n,
        labor_cents: 0n,
        margin_bp: 5_000n,
        health: HealthKey.Green,
      } as HomeView["places"][number],
    ],
  };
  const team: TeamView = {
    style: WorkStyleKey.Remote,
    people: 14,
    remote: 14,
    clocked_in: 11,
    states: 5,
    groups: [
      { state: "WA", remote: true, people: 6, clocked_in: 5 },
      { state: "OR", remote: true, people: 3, clocked_in: 2 },
    ],
  };
  withRouter(<HomeBody roles={[RoleKey.Owner]} home={home} style={WorkStyleKey.Remote} team={team} />);
  expect(await screen.findByRole("heading", { name: "Your team" })).toBeInTheDocument();
  expect(screen.getByText("Everyone works remotely, from 5 states. 11 clocked in now.")).toBeInTheDocument();
  expect(screen.getByText("Washington")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "See who works where" })).toHaveAttribute("href", "/admin/people");
  expect(screen.queryByRole("heading", { name: "Locations" })).toBeNull();
});

test("a mixed business keeps location health and adds remote people by state", async () => {
  const home: HomeView = {
    ...empty,
    places: [
      {
        unit_id: 3n,
        company_id: 2n,
        name: "Austin office",
        revenue_cents: 100_000n,
        expense_cents: 50_000n,
        labor_cents: 0n,
        margin_bp: 5_000n,
        health: HealthKey.Green,
      } as HomeView["places"][number],
    ],
  };
  const team: TeamView = {
    style: WorkStyleKey.Mixed,
    people: 4,
    remote: 1,
    clocked_in: 0,
    states: 1,
    groups: [
      { place_id: 3n, place_name: "Austin office", remote: false, people: 3, clocked_in: 0 },
      { state: "WA", remote: true, people: 1, clocked_in: 0 },
    ],
  };
  withRouter(<HomeBody roles={[RoleKey.Owner]} home={home} style={WorkStyleKey.Mixed} team={team} />);
  expect(await screen.findByText("3 at your places and 1 remote in 1 states. 0 clocked in now.")).toBeInTheDocument();
  expect(screen.getByText("Remote · WA")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Locations" })).toBeInTheDocument();
});

test("a place with no sales has no color and says so; one without a target offers to set it (#575)", () => {
  withRouter(
    <HomeBody
      roles={[RoleKey.Owner]}
      home={{
        ...empty,
        places: [
          { unit_id: 7n, company_id: 2n, name: "Bluebonnet Houston Office", health: HealthKey.Green, revenue_cents: 0n, expense_cents: 0n, labor_cents: 0n },
          { unit_id: 8n, company_id: 2n, name: "Golden Crumb South Congress", health: HealthKey.Green, revenue_cents: 1_883_000n, expense_cents: 1_500_000n, labor_cents: 400_000n, margin_bp: 2_034n },
        ],
      }}
    />,
  );
  return waitFor(() => {
    expect(screen.getByLabelText("Bluebonnet Houston Office, no data yet")).toBeInTheDocument();
    expect(screen.getByLabelText("Golden Crumb South Congress, no target set")).toBeInTheDocument();
    expect(screen.getByText("Set a target")).toBeInTheDocument();
    expect(screen.getByText("0 on track · 1 with no target · 1 with no sales")).toBeInTheDocument();
  });
});

// #742: the card counts the task list (budget approvals included), as the Needs you page and menu badge do.
test("Needs you counts every open task, not only claims, timesheets and bills", async () => {
  withRouter(
    <HomeBody roles={[RoleKey.Admin]} home={{ ...empty, needs_you: [], alerts: [{ kind: AlertKindKey.OverdueClient, level: HealthKey.Amber, text: "Pay is late", path: "/bills" }] }} taskCount={20} />,
  );
  const card = await screen.findByLabelText("Needs you");
  expect(card.textContent).toContain("21");
  expect(card.textContent).toContain("20 to do");
  expect(card.textContent).not.toContain("0 approvals");
});
