// Routes: the welcome link, then every menu screen inside the signed-in shell.
import { QueryClient } from "@tanstack/react-query";
import type { ComponentType } from "react";
import { Crumbs, type CrumbParent } from "./nav/Crumbs";
import { Navigate, Outlet, createRootRoute, createRoute, createRouter, type RouterHistory } from "@tanstack/react-router";
import { useAuth } from "./auth/auth";
import { ITEMS, CURRENT_RELEASE, homePath, isStaffOnly } from "./nav/menus";
import { lastSide } from "./home/WorkSwitch";
import { Centered, SignInPage } from "./pages/SignInPage";
import { Shell, useRoles } from "./shell/Shell";
import { PerfReviewsPage } from "./people/PerfReviews";
import { JoiningLeavingPage } from "./people/JoiningLeaving";
// Every screen loads on first visit (#44), so the first page load stays small.
import {
  AdminPage,
  AccessPage,
  ApprovalsPage,
  AlertsPage,
  ListsPage,
  OwnerMoneyPage,
  AskSettingsPage,
  SecurityPage,
  BankPage,
  BillsPage,
  BooksPage,
  AccountingStartPage,
  AccountantToolsPage,
  SharedFilesPage,
  SharedInvoicePage,
  SalesPage,
  BusinessSetupPage,
  ReportsPage,
  HomePage,
  SetupPage,
  IntegrationsPage,
  RolesPage,
  AccessReviewPage,
  OwnerHandoverPage,
  PlansPage,
  OversightPage,
  JoinPage,
  AuthReturnPage,
  ConfirmEmailPage,
  MoveSignInPage,
  InsightsPage,
  MePage,
  MorePage,
  PlaceholderPage,
  TasksPage,
  TodayPage,
  DashboardsPage,
  LocationsPage,
  AuditPage,
  SearchPage,
  OperationsPage,
  DashboardBuilderPage,
  PeoplePage,
  PayrollPage,
  TimePage,
  ExpensesPage,
  AskPage,
  WelcomePage,
  MyTrainingPage,
  TrainingPage,
  HeldItemsPage,
  LicensesPage,
  HrDocsPage,
  ChangesPage,
} from "./pages/lazy";

export const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, refetchOnWindowFocus: true } },
});

const rootRoute = createRootRoute({ component: Outlet });

const welcomeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/welcome", component: WelcomePage });
const joinRoute = createRoute({ getParentRoute: () => rootRoute, path: "/join", component: JoinPage });
// A phone's sign-in goes to Internet Identity and comes back here (#416).
const authReturnRoute = createRoute({ getParentRoute: () => rootRoute, path: "/auth/$way", component: () => <AuthReturnPage /> });
// Confirming your email from the link it sent (#369).
const confirmEmailRoute = createRoute({ getParentRoute: () => rootRoute, path: "/confirm-email", component: ConfirmEmailPage });
// Getting your access back on a new device (#376).
const moveSignInRoute = createRoute({ getParentRoute: () => rootRoute, path: "/move-sign-in", component: MoveSignInPage });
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
  const roles = useRoles();
  // Someone who works shifts and used "My work" last opens there (#458).
  const to = !isStaffOnly(roles) && roles.length > 0 && lastSide() === "mine" ? "/today" : homePath(roles);
  return <Navigate to={to} replace />;
}

const indexRoute = createRoute({ getParentRoute: () => appRoute, path: "/", component: Landing });

const screenRoutes = ITEMS.filter((i) => i.release <= CURRENT_RELEASE).map((item) =>
  createRoute({
    getParentRoute: () => appRoute,
    path: item.path,
    component: function Screen() {
      const roles = useRoles();
      if (item.id === "home") return <HomePage />;
      if (item.id === "admin") return <AdminPage />;
      if (item.id === "books") return <BooksPage />;
      if (item.id === "accounting") return <AccountingStartPage />;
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
      if (item.id === "today") return <TodayPage />;
      if (item.id === "locations") return <LocationsPage />;
      if (item.id === "ask") return <AskPage />;
      return <PlaceholderPage item={item} />;
    },
  }),
);

// Admin sub-pages (reached from Admin; the canister decides who may use them).
const integrationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/integrations", component: underAdmin(IntegrationsPage) });
// Inviting moved into People and access (0102): old links open it on the invite form.
const invitationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/invitations", component: () => <Navigate to="/admin/access" search={{ add: "new" }} replace /> });
const accessRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/access", component: underAdmin(AccessPage) });
const approvalsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/approvals", component: underAdmin(ApprovalsPage) });
const listsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/lists", component: underAdmin(ListsPage) });
const askSettingsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/ask", component: underAdmin(AskSettingsPage) });
const alertsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/alerts", component: underAdmin(AlertsPage) });
const securityRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/security", component: underAdmin(SecurityPage) });
const ownerMoneyRoute = createRoute({ getParentRoute: () => appRoute, path: "/accounting/loans", component: under("accounting", OwnerMoneyPage) });
const rolesRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/roles", component: underAdmin(RolesPage) });
const plansRoute = createRoute({ getParentRoute: () => appRoute, path: "/plans", component: PlansPage });
const ownerRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/owner", component: underAdmin(OwnerHandoverPage) });
const oversightRoute = createRoute({ getParentRoute: () => appRoute, path: "/oversight", component: OversightPage });
const accessReviewRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/access-review", component: underAdmin(AccessReviewPage) });
const businessRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/business", component: underAdmin(BusinessSetupPage) });
const peopleRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/people", component: PeoplePage });
const perfReviewsRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/reviews", component: under("people", PerfReviewsPage) });
const joiningRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/joining", component: under("people", JoiningLeavingPage) });
const myTrainingRoute = createRoute({ getParentRoute: () => appRoute, path: "/me/training", component: MyTrainingPage });
const trainingRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/training", component: under("people", TrainingPage) });
const licensesRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/licenses", component: under("people", LicensesPage) });
const changesRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/changes", component: under("people", ChangesPage) });
const hrDocsRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/documents", component: under("people", HrDocsPage) });
const heldItemsRoute = createRoute({ getParentRoute: () => appRoute, path: "/people/items", component: under("people", HeldItemsPage) });
const payrollRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/payroll", component: under("people", PayrollPage) });
const dashboardsRoute = createRoute({ getParentRoute: () => appRoute, path: "/dashboards", component: under("insights", DashboardsPage) });
// Built from Insights › Dashboards (0102); the address stays.
const dashboardBuilderRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/dashboards", component: under("insights", DashboardBuilderPage) });
const auditRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/audit", component: underAdmin(AuditPage) });
const operationsRoute = createRoute({ getParentRoute: () => appRoute, path: "/admin/operations", component: underAdmin(OperationsPage) });
const searchRoute = createRoute({ getParentRoute: () => appRoute, path: "/search", component: SearchPage });
// Tasks became Home › Needs you (0078): old links, emails and pins still land, with their filter.
const tasksRoute = createRoute({ getParentRoute: () => appRoute, path: "/tasks", component: () => <Navigate to="/home/needs-you" search={(s: Record<string, unknown>) => s} replace /> });
// Accounting › Accountant tools (#642): every accountant screen, one click away.
const accountantToolsRoute = createRoute({ getParentRoute: () => appRoute, path: "/accounting/tools", component: AccountantToolsPage });
const setupRoute = createRoute({ getParentRoute: () => appRoute, path: "/setup", component: SetupPage });

/** A sub-page with the breadcrumb of its place in the menu above it (#371, #386). */
function under(parent: CrumbParent, Page: ComponentType) {
  return function SubPage() {
    return (
      <>
        <Crumbs parent={parent} />
        <Page />
      </>
    );
  };
}
function underAdmin(Page: ComponentType) {
  return under("admin", Page);
}

const routeTree = rootRoute.addChildren([
  welcomeRoute,
  joinRoute,
  authReturnRoute,
  confirmEmailRoute,
  moveSignInRoute,
  invoiceLinkRoute,
  shareLinkRoute,
  appRoute.addChildren([
    indexRoute,
    ...screenRoutes,
    integrationsRoute,
    invitationsRoute,
    accessRoute,
    approvalsRoute,
    listsRoute,
    askSettingsRoute,
    alertsRoute,
    securityRoute,
    ownerMoneyRoute,
    rolesRoute,
    accessReviewRoute,
    ownerRoute,
    plansRoute,
    oversightRoute,
    businessRoute,
    peopleRoute,
    payrollRoute,
    perfReviewsRoute,
    joiningRoute,
    trainingRoute,
    myTrainingRoute,
    heldItemsRoute,
    licensesRoute,
    hrDocsRoute,
    changesRoute,
    dashboardsRoute,
    dashboardBuilderRoute,
    auditRoute,
    operationsRoute,
    searchRoute,
    setupRoute,
    tasksRoute,
    accountantToolsRoute,
  ]),
]);

export function makeRouter(history?: RouterHistory) {
  return createRouter({
    routeTree,
    history,
    defaultNotFoundComponent: () => <Navigate to="/" replace />,
  });
}
