// Screens loaded on first visit (#44): each becomes its own chunk, so the first
// page load carries only sign-in and the shell. Keep this list in step with router.tsx.
import { lazy } from "react";

export const AdminPage = lazy(() => import("./AdminPage").then((m) => ({ default: m.AdminPage })));
export const BankPage = lazy(() => import("./BankPage").then((m) => ({ default: m.BankPage })));
export const BillsPage = lazy(() => import("./BillsPage").then((m) => ({ default: m.BillsPage })));
export const BooksPage = lazy(() => import("./BooksPage").then((m) => ({ default: m.BooksPage })));
export const SharedFilesPage = lazy(() => import("./SharedFilesPage").then((m) => ({ default: m.SharedFilesPage })));
export const SharedInvoicePage = lazy(() => import("./SharedInvoicePage").then((m) => ({ default: m.SharedInvoicePage })));
export const SalesPage = lazy(() => import("./SalesPage").then((m) => ({ default: m.SalesPage })));
export const BusinessSetupPage = lazy(() => import("./BusinessSetupPage").then((m) => ({ default: m.BusinessSetupPage })));
export const OversightPage = lazy(() => import("./OversightPage").then((m) => ({ default: m.OversightPage })));
export const PlansPage = lazy(() => import("./PlansPage").then((m) => ({ default: m.PlansPage })));
export const ReportsPage = lazy(() => import("./ReportsPage").then((m) => ({ default: m.ReportsPage })));
export const HomePage = lazy(() => import("./HomePage").then((m) => ({ default: m.HomePage })));
export const SetupPage = lazy(() => import("./SetupPage").then((m) => ({ default: m.SetupPage })));
export const IntegrationsPage = lazy(() => import("./IntegrationsPage").then((m) => ({ default: m.IntegrationsPage })));
export const RolesPage = lazy(() => import("./RolesPage").then((m) => ({ default: m.RolesPage })));
export const AccessReviewPage = lazy(() => import("./AccessReviewPage").then((m) => ({ default: m.AccessReviewPage })));
export const OwnerHandoverPage = lazy(() => import("./OwnerHandoverPage").then((m) => ({ default: m.OwnerHandoverPage })));
export const InvitationsPage = lazy(() => import("./InvitationsPage").then((m) => ({ default: m.InvitationsPage })));
export const JoinPage = lazy(() => import("./JoinPage").then((m) => ({ default: m.JoinPage })));
export const AuthReturnPage = lazy(() => import("./AuthReturnPage").then((m) => ({ default: m.AuthReturnPage })));
export const MoveSignInPage = lazy(() => import("./MoveSignInPage").then((m) => ({ default: m.MoveSignInPage })));
export const ConfirmEmailPage = lazy(() => import("./ConfirmEmailPage").then((m) => ({ default: m.ConfirmEmailPage })));
export const InsightsPage = lazy(() => import("./InsightsPage").then((m) => ({ default: m.InsightsPage })));
export const MePage = lazy(() => import("./ScreenPages").then((m) => ({ default: m.MePage })));
export const MorePage = lazy(() => import("./ScreenPages").then((m) => ({ default: m.MorePage })));
export const PlaceholderPage = lazy(() => import("./ScreenPages").then((m) => ({ default: m.PlaceholderPage })));
export const TodayPage = lazy(() => import("./TodayPage").then((m) => ({ default: m.TodayPage })));
export const TasksPage = lazy(() => import("./TasksPage").then((m) => ({ default: m.TasksPage })));
export const DashboardsPage = lazy(() => import("../dashboards/DashboardsPage").then((m) => ({ default: m.DashboardsPage })));
export const LocationsPage = lazy(() => import("../map/LocationsPage").then((m) => ({ default: m.LocationsPage })));
export const AuditPage = lazy(() => import("../search/AuditPage").then((m) => ({ default: m.AuditPage })));
export const SearchPage = lazy(() => import("../search/SearchPage").then((m) => ({ default: m.SearchPage })));
export const OperationsPage = lazy(() => import("../ops/OperationsPage").then((m) => ({ default: m.OperationsPage })));
export const DashboardBuilderPage = lazy(() => import("../dashboards/DashboardBuilder").then((m) => ({ default: m.DashboardBuilderPage })));
export const PayrollPage = lazy(() => import("./PayrollPage").then((m) => ({ default: m.PayrollPage })));
export const PeoplePage = lazy(() => import("./PeoplePage").then((m) => ({ default: m.PeoplePage })));
export const TimePage = lazy(() => import("./TimePage").then((m) => ({ default: m.TimePage })));
export const ExpensesPage = lazy(() => import("./ExpensesPage").then((m) => ({ default: m.ExpensesPage })));
export const AskPage = lazy(() => import("../assistant/Ask").then((m) => ({ default: m.AskPage })));
export const WelcomePage = lazy(() => import("./WelcomePage").then((m) => ({ default: m.WelcomePage })));
// New hires without access yet see their onboarding (#44: kept off the first load).
export const OnboardingGate = lazy(() => import("../people/NewHireHome").then((m) => ({ default: m.OnboardingGate })));
export const AskPanel = lazy(() => import("../assistant/AskPanel").then((m) => ({ default: m.AskPanel })));
export const MyTrainingPage = lazy(() => import("../people/MyTraining").then((m) => ({ default: m.MyTrainingPage })));
export const TrainingPage = lazy(() => import("../people/Training").then((m) => ({ default: m.TrainingPage })));
