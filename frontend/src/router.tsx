// Routes: the welcome link, then every menu screen inside the signed-in shell.
import { QueryClient } from "@tanstack/react-query";
import { Navigate, Outlet, createRootRoute, createRoute, createRouter, type RouterHistory } from "@tanstack/react-router";
import { useAuth } from "./auth/auth";
import { ITEMS, CURRENT_RELEASE, homePath } from "./nav/menus";
import { AdminPage } from "./pages/AdminPage";
import { BankPage } from "./pages/BankPage";
import { BillsPage } from "./pages/BillsPage";
import { BooksPage } from "./pages/BooksPage";
import { SharedFilesPage } from "./pages/SharedFilesPage";
import { SharedInvoicePage } from "./pages/SharedInvoicePage";
import { SalesPage } from "./pages/SalesPage";
import { BusinessSetupPage } from "./pages/BusinessSetupPage";
import { ReportsPage } from "./pages/ReportsPage";
import { HomePage } from "./pages/HomePage";
import { SetupPage } from "./pages/SetupPage";
import { IntegrationsPage } from "./pages/IntegrationsPage";
import { InvitationsPage } from "./pages/InvitationsPage";
import { JoinPage } from "./pages/JoinPage";
import { InsightsPage } from "./pages/InsightsPage";
import { MePage, MorePage, PlaceholderPage } from "./pages/ScreenPages";
import { TasksPage } from "./pages/TasksPage";
import { DashboardsPage } from "./dashboards/DashboardsPage";
import { LocationsPage } from "./map/LocationsPage";
import { AuditPage } from "./search/AuditPage";
import { SearchPage } from "./search/SearchPage";
import { OperationsPage } from "./ops/OperationsPage";
import { DashboardBuilderPage } from "./dashboards/DashboardBuilder";
import { PeoplePage } from "./pages/PeoplePage";
import { TimePage } from "./pages/TimePage";
import { ExpensesPage } from "./pages/ExpensesPage";
import { AskPage } from "./assistant/Ask";
import { Centered, SignInPage } from "./pages/SignInPage";
import { WelcomePage } from "./pages/WelcomePage";
import { Shell, useRoles, useScope } from "./shell/Shell";

export const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, refetchOnWindowFocus: true } },
});

const rootRoute = createRootRoute({ component: Outlet });

const welcomeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/welcome", component: WelcomePage });
const joinRoute = createRoute({ getParentRoute: () => rootRoute, path: "/join", component: JoinPage });
// A client opens their invoice from its private link, without signing in (#86).
// Files shared by link: the visitor signs in, no account needed (#80).
const shareLinkRoute = createRoute({ getParentRoute: () => rootRoute, path: "/share", component: SharedFilesPage });
const invoiceLinkRoute = createRoute({ getParentRoute: () => rootRoute, path: "/invoice", component: () => <SharedInvoicePage /> });

function SignedIn() {
  const { state } = useAuth();
  if (state === "loading") return <Centered>Loading…</Centered>;
  if (state === "signed-out") return <SignInPage />;
  return <Shell />;
}

const appRoute = createRoute({ getParentRoute: () => rootRoute, id: "app", component: SignedIn });

function Landing() {
  return <Navigate to={homePath(useRoles())} replace />;
}

const indexRoute = createRoute({ getParentRoute: () => appRoute, path: "/", component: Landing });

const screenRoutes = ITEMS.filter((i) => i.release <= CURRENT_RELEASE).map((item) =>
  createRoute({
    getParentRoute: () => appRoute,
    path: item.path,
    component: function Screen() {
      const roles = useRoles();
      const scope = useScope();
      if (item.id === "home") return <HomePage />;
      if (item.id === "admin") return <AdminPage roles={roles} scope={scope} />;
      if (item.id === "books") return <BooksPage />;
      if (item.id === "reports") return <ReportsPage />;
      if (item.id === "insights") return <InsightsPage />;
      if (item.id === "more") return <MorePage roles={roles} />;
      if (item.id === "me") return <MePage roles={roles} />;
      if (item.id === "time") return <TimePage />;
      if (item.id === "expenses") return <ExpensesPage />;
      if (item.id === "bank") return <BankPage />;
      if (item.id === "bills") return <BillsPage />;
      if (item.id === "sales") return <SalesPage />;
      if (item.id === "tasks") return <TasksPage />;
      if (item.id === "locations") return <LocationsPage />;
      if (item.id === "ask") return <AskPage />;
      return <PlaceholderPage item={item} />;
    },
  }),
);

// Admin sub-pages (reached from Admin; the canister decides who may use them).
const integrationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/integrations", component: IntegrationsPage });
const invitationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/invitations", component: InvitationsPage });
const businessRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/business", component: BusinessSetupPage });
const peopleRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/people", component: PeoplePage });
const dashboardsRoute = createRoute({ getParentRoute: () => appRoute, path: "/dashboards", component: DashboardsPage });
const dashboardBuilderRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/dashboards", component: DashboardBuilderPage });
const auditRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/audit", component: AuditPage });
const operationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/operations", component: OperationsPage });
const searchRoute = createRoute({ getParentRoute: () => appRoute, path: "/search", component: SearchPage });
const setupRoute = createRoute({ getParentRoute: () => appRoute, path: "/setup", component: SetupPage });

const routeTree = rootRoute.addChildren([
  welcomeRoute,
  joinRoute,
  invoiceLinkRoute,
  shareLinkRoute,
  appRoute.addChildren([
    indexRoute,
    ...screenRoutes,
    integrationsRoute,
    invitationsRoute,
    businessRoute,
    peopleRoute,
    dashboardsRoute,
    dashboardBuilderRoute,
    auditRoute,
    operationsRoute,
    searchRoute,
    setupRoute,
  ]),
]);

export function makeRouter(history?: RouterHistory) {
  return createRouter({
    routeTree,
    history,
    defaultNotFoundComponent: () => <Navigate to="/" replace />,
  });
}
