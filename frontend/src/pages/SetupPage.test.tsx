import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider, Outlet } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AccessMode, NodeKindKey, RoleKey, SetupChange, SetupStatus, SetupStepKey, type GrantView, type NodeView, type SetupStepView } from "../bindings/organization/organization";
import { managesOrganization, minutesLeft, summarize } from "../setup/steps";
import { SetupCard } from "./HomePage";
import { SetupScreen } from "./SetupPage";
import { WorkStyleKey } from "../bindings/organization/organization";

const ORDER = [
  SetupStepKey.Entities,
  SetupStepKey.Locations,
  SetupStepKey.Banks,
  SetupStepKey.OpeningBalances,
  SetupStepKey.Team,
  SetupStepKey.Limits,
  SetupStepKey.PointOfSale,
  SetupStepKey.Dashboard,
];
const AVAILABLE = new Set<SetupStepKey>(ORDER.filter((s) => s !== SetupStepKey.Dashboard));

function steps(status: Partial<Record<SetupStepKey, SetupStatus>> = {}): SetupStepView[] {
  return ORDER.map((step) => ({
    step,
    status: status[step] ?? SetupStatus.NotStarted,
    available: AVAILABLE.has(step),
    skippable: step !== SetupStepKey.Entities,
    manual_done: step === SetupStepKey.Limits,
  }));
}

/** Renders inside a router so Links work. */
function withRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return render(<RouterProvider router={router} />);
}

test("progress counts done steps and the minutes left", () => {
  const s = steps({ [SetupStepKey.Entities]: SetupStatus.Done, [SetupStepKey.Banks]: SetupStatus.Skipped });
  expect(summarize(s)).toMatchObject({ done: 1, skipped: 1, total: 8, finished: false, next: SetupStepKey.Locations });
  expect(minutesLeft(s)).toBe(4 + 5 + 5 + 3 + 3 + 2);
  const all = steps(Object.fromEntries(ORDER.map((k) => [k, SetupStatus.Skipped])));
  expect(summarize(all).finished).toBe(true);
});

test("only an operating owner or admin at the organization gets the checklist", () => {
  const nodes = [{ id: 1n, kind: NodeKindKey.Organization } as NodeView, { id: 2n, kind: NodeKindKey.Location } as NodeView];
  const g = (role: RoleKey, node_id: bigint, mode = AccessMode.Operate) => ({ role, node_id, mode }) as GrantView;
  expect(managesOrganization([g(RoleKey.Owner, 1n)], nodes)).toBe(true);
  expect(managesOrganization([g(RoleKey.Admin, 1n)], nodes)).toBe(true);
  expect(managesOrganization([g(RoleKey.Admin, 1n, AccessMode.Oversee)], nodes)).toBe(false);
  expect(managesOrganization([g(RoleKey.LocationManager, 2n)], nodes)).toBe(false);
});

test("Home shows each step with progress, and leaves once everything is done or skipped", async () => {
  const { unmount } = withRouter(<SetupCard steps={steps({ [SetupStepKey.Entities]: SetupStatus.Done, [SetupStepKey.Banks]: SetupStatus.Skipped })} />);
  expect(await screen.findByText(/1 of 8 done/)).toBeInTheDocument();
  expect(screen.getByText("Bank accounts (skipped)")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "13");
  expect(screen.getByRole("link", { name: "Continue setup" })).toHaveAttribute("href", "/setup");
  unmount();
  withRouter(<SetupCard steps={steps(Object.fromEntries(ORDER.map((k) => [k, SetupStatus.Done])))} />);
  await waitFor(() => expect(screen.queryByTestId("setup-card")).not.toBeInTheDocument());
});

test("setup opens at the first open step, links to its screen, and skips", async () => {
  const onChange = vi.fn(async () => {});
  withRouter(<SetupScreen steps={steps({ [SetupStepKey.Entities]: SetupStatus.Done })} onChange={onChange} onFinishLater={() => {}} />);
  expect(await screen.findByRole("heading", { name: "Locations" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Add a location" })).toHaveAttribute("href", "/admin/business");
  fireEvent.click(screen.getByRole("button", { name: "Skip for now" }));
  await waitFor(() => expect(onChange).toHaveBeenCalledWith(SetupStepKey.Locations, SetupChange.Skip));
  // Moves on to the next step.
  expect(await screen.findByRole("heading", { name: "Bank accounts" })).toBeInTheDocument();
});

test("the bank step leads to Bank, Accounts (#527)", async () => {
  withRouter(<SetupScreen steps={steps({ [SetupStepKey.Entities]: SetupStatus.Done, [SetupStepKey.Locations]: SetupStatus.Done })} onChange={vi.fn()} onFinishLater={() => {}} />);
  expect(await screen.findByRole("heading", { name: "Bank accounts" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Add a bank account" })).toHaveAttribute("href", "/bank?tab=accounts");
  expect(screen.getByRole("button", { name: "Skip for now" })).toBeInTheDocument();
});

test("steps whose feature hasn't shipped say so and offer only a skip", async () => {
  const all = steps(Object.fromEntries(ORDER.filter((s) => s !== SetupStepKey.Dashboard).map((s) => [s, SetupStatus.Done])));
  withRouter(<SetupScreen steps={all} onChange={vi.fn()} onFinishLater={() => {}} />);
  expect(await screen.findByRole("heading", { name: "Your dashboard" })).toBeInTheDocument();
  expect(screen.getByTestId("step-status")).toHaveTextContent(/arrive with the dashboard builder/);
  expect(screen.getByRole("button", { name: "Skip for now" })).toBeInTheDocument();
});

test("the first company can't be skipped; limits can be accepted as suggested; skips can be undone", async () => {
  const onChange = vi.fn(async () => {});
  withRouter(<SetupScreen steps={steps({ [SetupStepKey.Team]: SetupStatus.Skipped })} onChange={onChange} onFinishLater={() => {}} />);
  expect(await screen.findByRole("heading", { name: "Business and entities" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Skip for now" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /Roles and approval limits/ }));
  fireEvent.click(screen.getByRole("button", { name: "Use suggested limits" }));
  await waitFor(() => expect(onChange).toHaveBeenCalledWith(SetupStepKey.Limits, SetupChange.MarkDone));
  fireEvent.click(screen.getByRole("button", { name: /Invite your team/ }));
  fireEvent.click(screen.getByRole("button", { name: "Undo skip" }));
  await waitFor(() => expect(onChange).toHaveBeenCalledWith(SetupStepKey.Team, SetupChange.Reopen));
});

test("after the first company, setup asks how the team works and saves it", async () => {
  const onWorkStyle = vi.fn(async () => {});
  withRouter(<SetupScreen steps={steps({ [SetupStepKey.Entities]: SetupStatus.Done })} onChange={vi.fn(async () => {})} onFinishLater={() => {}} workStyle={null} onWorkStyle={onWorkStyle} />);
  expect(await screen.findByRole("heading", { name: "How does your team work?" })).toBeInTheDocument();
  expect(screen.getByText(/1 of 9 done/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: /Remote or virtual office/ }));
  expect(screen.getByText(/Point of sale leaves setup/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(onWorkStyle).toHaveBeenCalledWith(WorkStyleKey.Remote));
});

test("a remote business sees the Locations step as its business address", async () => {
  withRouter(
    <SetupScreen
      steps={steps({ [SetupStepKey.Entities]: SetupStatus.Done }).filter((s) => s.step !== SetupStepKey.PointOfSale)}
      onChange={vi.fn(async () => {})}
      onFinishLater={() => {}}
      workStyle={WorkStyleKey.Remote}
      onWorkStyle={vi.fn(async () => {})}
    />,
  );
  expect(await screen.findByRole("heading", { name: "Business address" })).toBeInTheDocument();
  expect(screen.getByText(/2 of 8 done/)).toBeInTheDocument();
});
