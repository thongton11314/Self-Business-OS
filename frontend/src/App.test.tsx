import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { Api } from "./api/organization";
import { AuthValueProvider, type Auth } from "./auth/auth";
import { AccessMode, LimitKindKey, NodeKindKey, RoleKey, type ApprovalLimitView, type GrantView, type GrantRequest, type SetApprovalLimit } from "./bindings/organization/organization";
import { makeRouter } from "./router";

const me = Principal.fromText("aaaaa-aa");

function fakeApi(roles: RoleKey[], mode: AccessMode = AccessMode.Operate): Api {
  const grants: GrantView[] = roles.map((role, i) => ({
    id: BigInt(i + 1),
    principal: me,
    role,
    node_id: 1n,
    mode,
    valid_from_ns: 0n,
  }));
  const pending: GrantView[] = [];
  const limits: ApprovalLimitView[] = [{ kind: LimitKindKey.Journal, role: RoleKey.Accountant, limit_cents: 500_000n, is_default: true }];
  return {
    whoami: async () => ({ __kind__: "Ok", Ok: { principal: me, grants } }),
    list_nodes: async () => ({
      __kind__: "Ok",
      Ok: [
        { id: 1n, name: "Sample Org", kind: NodeKindKey.Organization, time_zone: "America/Chicago", archived: false },
        { id: 2n, parent_id: 1n, name: "Company A", kind: NodeKindKey.LegalEntity, time_zone: "America/Chicago", archived: false },
      ],
    }),
    time_zones: async () => ["America/Chicago"],
    my_time: async () => ({ __kind__: "Ok", Ok: { in_directory: false, places: [], recent: [] } }),
    clocked_in: async () => ({ __kind__: "Ok", Ok: [] }),
    time_tag_rules: async () => ({ __kind__: "Ok", Ok: [] }),
    timesheets_to_approve: async () => ({ __kind__: "Ok", Ok: [] }),
    redeem_owner_invite: async () => ({ __kind__: "Ok", Ok: 1n }),
    list_grants: async () => ({ __kind__: "Ok", Ok: grants }),
    list_pending_grants: async () => ({ __kind__: "Ok", Ok: [...pending] }),
    grant_access: async (req: GrantRequest) => {
      pending.push({ ...req, id: 99n, valid_from_ns: 86_400_000_000_000n, valid_to_ns: req.valid_to_ns });
      return { __kind__: "Ok", Ok: 99n };
    },
    revoke_access: async () => ({ __kind__: "Ok", Ok: null }),
    list_approval_limits: async () => ({ __kind__: "Ok", Ok: limits.map((l) => ({ ...l })) }),
    set_approval_limit: async (req: SetApprovalLimit) => {
      limits[0] = { ...limits[0], limit_cents: req.limit_cents, is_default: false };
      return { __kind__: "Ok", Ok: null };
    },
  } as unknown as Api;
}

function renderApp(auth: Partial<Auth>, path = "/") {
  localStorage.clear();
  const value: Auth = { state: "signed-in", principal: me.toText(), signIn: vi.fn(), signOut: vi.fn(), ...auth };
  const router = makeRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AuthValueProvider value={value}>
        <RouterProvider router={router} />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
}

const items = (nav: HTMLElement) =>
  within(nav)
    .getAllByRole("link")
    .map((a) => a.textContent);

test("signed out: the sign-in screen", async () => {
  renderApp({ state: "signed-out" });
  expect(await screen.findByRole("button", { name: "I joined with a passkey" })).toBeInTheDocument();
});

test("a principal with no grant is denied", async () => {
  renderApp({ api: fakeApi([]) });
  expect(await screen.findByRole("heading", { name: "No access yet" })).toBeInTheDocument();
  expect(screen.getByText(me.toText())).toBeInTheDocument();
  expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
});

test("staff get Today, Time, Expenses, Ask, Me on the bottom bar and land on Today", async () => {
  renderApp({ api: fakeApi([RoleKey.Staff]) });
  const bar = await screen.findByRole("navigation", { name: "Bottom bar" });
  expect(items(bar)).toEqual(["Today", "Time", "Expenses", "Ask", "Me"]);
  expect(await screen.findByRole("heading", { name: "Today" })).toBeInTheDocument();
});

test("the owner's desktop menu", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) });
  const menu = await screen.findByRole("navigation", { name: "Main menu" });
  // Grouped by the work (0067, board 60): on Home only the group headings show,
  // with Settings at the bottom; the group in use opens.
  expect(items(menu)).toEqual(["Home", "Overview", "Needs you", "Sales", "Expenses", "Bank", "People", "Insights", "Reports", "Accounting", "Settings"]);
  // Tasks is Home › Needs you (0078): on Home, Overview is the current item.
  expect(within(menu).getByRole("link", { name: "Overview" })).toHaveAttribute("aria-current", "page");
  expect(items(screen.getByRole("navigation", { name: "Bottom bar" }))).toEqual(["Home", "Time", "Ask", "Reports", "More"]);
  expect(await screen.findByRole("combobox", { name: "Scope" })).toHaveDisplayValue("Organization: Sample Org");
});

test("on Settings only Settings is open, under Pinned at the bottom of the menu (0067)", async () => {
  const pins = [{ path: "/bank?tab=inbox", title: "Bank · Inbox" }];
  renderApp({ api: { ...fakeApi([RoleKey.Owner]), my_pins: async () => ({ __kind__: "Ok", Ok: pins }) } as unknown as Api }, "/admin");
  const menu = await screen.findByRole("navigation", { name: "Main menu" });
  // Pinned screens sit above Settings.
  expect(await within(menu).findByRole("link", { name: "Bank · Inbox" })).toHaveAttribute("href", "/bank?tab=inbox");
  const links = items(menu);
  expect(links.slice(-13)).toEqual([
    "Settings",
    "Business profile",
    "Lists",
    "People and access",
    "Owners and Global Admins",
    "Roles",
    "Approval rules",
    "Connections",
    "Ask assistant",
    "Alerts and emails",
    "Security",
    "App health",
    "Audit trail",
  ]);
  expect(links).not.toContain("Invoices");
  // One job per tab, under three headings (0102).
  for (const heading of ["Your business", "People", "The app"]) expect(within(menu).getAllByText(heading).length).toBeGreaterThan(0);
  expect(within(menu).getByRole("link", { name: "Settings" })).toHaveAttribute("href", "/admin");
  expect(await screen.findByRole("heading", { level: 1, name: "Settings" })).toBeInTheDocument();
});

test("the Settings home lists every tab with what it does (0102)", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) }, "/admin");
  const people = await screen.findByRole("region", { name: "People" });
  const card = within(people).getByRole("link", { name: /People and access/ });
  expect(card).toHaveAttribute("href", "/admin/access");
  expect(card).toHaveTextContent(/review it every 90 days/);
  expect(within(screen.getByRole("region", { name: "The app" })).getByRole("link", { name: /Security/ })).toHaveAttribute("href", "/admin/security");
  expect(within(screen.getByRole("region", { name: "Your business" })).getByRole("link", { name: /Lists/ })).toHaveAttribute("href", "/admin/lists");
});

test("old invitation links open People and access on the invite form (0102)", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) }, "/admin/invitations");
  expect(await screen.findByRole("heading", { level: 1, name: "People and access" })).toBeInTheDocument();
  expect(await screen.findByRole("button", { name: "They're new: send an invite" })).toHaveAttribute("aria-pressed", "true");
});

test("the welcome link asks the owner to sign in first", async () => {
  window.history.replaceState(null, "", `/welcome#${"ab".repeat(32)}`);
  renderApp({ state: "signed-out" }, "/welcome");
  expect(await screen.findByRole("heading", { name: "Welcome to Business OS" })).toBeInTheDocument();
  expect(window.location.hash).toBe("");
  expect(sessionStorage.getItem("bos.invite")).toBe("ab".repeat(32));
});

test("signed in with an invite: name the business", async () => {
  sessionStorage.setItem("bos.invite", "cd".repeat(32));
  renderApp({ api: fakeApi([]) }, "/welcome");
  expect(await screen.findByRole("heading", { name: "Name your business" })).toBeInTheDocument();
  expect(await screen.findByRole("option", { name: "America/Chicago" })).toBeInTheDocument();
});

test("the welcome form offers a retry when time zones fail to load", async () => {
  sessionStorage.setItem("bos.invite", "cd".repeat(32));
  const api = fakeApi([]);
  let calls = 0;
  api.time_zones = async () => {
    calls += 1;
    if (calls === 1) throw new Error("offline");
    return ["America/Chicago"];
  };
  renderApp({ api }, "/welcome");
  fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("option", { name: "America/Chicago" })).toBeInTheDocument();
});

test("the owner gives Admin access, which waits 24 hours", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) }, "/admin/access");
  expect(await screen.findByRole("heading", { name: "Who has access" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Open the review" })).toHaveAttribute("href", "/admin/access-review");
  fireEvent.click(screen.getByRole("button", { name: "They already use Business OS" }));
  fireEvent.change(screen.getByLabelText("Sign-in ID"), { target: { value: "2vxsx-fae" } });
  fireEvent.change(screen.getByLabelText("Role"), { target: { value: RoleKey.Admin } });
  fireEvent.click(screen.getByRole("button", { name: "Give access" }));
  expect(await screen.findByText(/starts in 24 hours/)).toBeInTheDocument();
  expect(await screen.findByRole("heading", { name: "Waiting to start" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
});

test("the owner edits approval limits on Approval rules (0102)", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) }, "/admin/approvals");
  expect(await screen.findByRole("heading", { level: 1, name: "Approval rules" })).toBeInTheDocument();
  const field = await screen.findByLabelText("Manual journals, Accountant");
  expect(field).toHaveValue("5000.00");
  fireEvent.change(field, { target: { value: "1,000" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByLabelText("Manual journals, Accountant")).toBeInTheDocument();
});

// A Global Admin holds every Owner permission, approval limits included (0088, #739).
test("an admin changes limits as the owner does, and can't hand out Admin", async () => {
  renderApp({ api: fakeApi([RoleKey.Admin]) }, "/admin/approvals");
  expect((await screen.findAllByRole("button", { name: "Save" })).length).toBeGreaterThan(0);
  expect(screen.queryByText("$5,000.00")).not.toBeInTheDocument();
  cleanup();
  renderApp({ api: fakeApi([RoleKey.Admin]) }, "/admin/access");
  fireEvent.click(await screen.findByRole("button", { name: "They already use Business OS" }));
  const roleOptions = within(screen.getByLabelText("Role"))
    .getAllByRole("option")
    .map((o) => o.textContent);
  expect(roleOptions).not.toContain("Admin");
  expect(roleOptions).not.toContain("Owner");
});

test("a failed pending-grants load is shown, not hidden", async () => {
  const api = fakeApi([RoleKey.Owner]);
  api.list_pending_grants = async () => {
    throw new Error("offline");
  };
  renderApp({ api }, "/admin/access");
  expect(await screen.findByText(/Couldn't load the grants waiting to start/)).toBeInTheDocument();
});

test("an owner in oversee mode reads access and limits but gets no actions", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner], AccessMode.Oversee) }, "/admin/approvals");
  expect(await screen.findByText("$5,000.00")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Save" })).not.toBeInTheDocument();
  cleanup();
  renderApp({ api: fakeApi([RoleKey.Owner], AccessMode.Oversee) }, "/admin/access");
  expect(await screen.findByRole("heading", { name: "Who has access" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "They already use Business OS" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Give access" })).not.toBeInTheDocument();
});

test("the owner changes someone's role instead of a second invite, and sees anyone with two roles", async () => {
  const api = fakeApi([RoleKey.Owner]);
  const alex = Principal.fromText("2vxsx-fae");
  const own = (await api.whoami()) as { Ok: { grants: GrantView[] } };
  const theirs: GrantView[] = [
    { id: 7n, principal: alex, role: RoleKey.Staff, node_id: 1n, mode: AccessMode.Operate, valid_from_ns: 0n },
    { id: 8n, principal: alex, role: RoleKey.Accountant, node_id: 1n, mode: AccessMode.Operate, valid_from_ns: 0n },
  ];
  api.list_grants = async () => ({ __kind__: "Ok", Ok: [...own.Ok.grants, ...theirs] });
  const change = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: 9n }));
  (api as unknown as { change_role: typeof change }).change_role = change;
  renderApp({ api }, "/admin/access");
  const stacked = await screen.findByRole("region", { name: "More than one role" });
  expect(stacked).toHaveTextContent(/Staff, Accountant/);
  fireEvent.click(screen.getAllByRole("button", { name: "Change role" })[0]);
  const form = await screen.findByRole("form", { name: /Change .* role/ });
  fireEvent.change(within(form).getByLabelText("New role"), { target: { value: RoleKey.Admin } });
  expect(within(form).getByText(/Starts in 24 hours\. They stay Staff/)).toBeInTheDocument();
  fireEvent.click(within(form).getByRole("button", { name: "Change role" }));
  await vi.waitFor(() => expect(change).toHaveBeenCalledWith(expect.objectContaining({ grant_id: 7n, role: RoleKey.Admin })));
});

test("staff find their sign-in ID under Technical details; the owner sees it plainly (#421)", async () => {
  renderApp({ api: fakeApi([RoleKey.Staff]) }, "/me");
  const summary = await screen.findByText("Technical details");
  expect(summary.closest("details")).not.toHaveAttribute("open");
  expect(screen.getByText("Sign-in ID").closest("details")).toBe(summary.closest("details"));
  cleanup();
  renderApp({ api: fakeApi([RoleKey.Owner]) }, "/me");
  expect(await screen.findByText("Sign-in ID")).toBeInTheDocument();
  expect(screen.getByText("Sign-in ID").closest("details")).toBeNull();
  expect(screen.queryByText("Technical details")).toBeNull();
});

// "My work" switch (#458, board 57).
function withJob(roles: RoleKey[], open = false): Api {
  const api = fakeApi(roles);
  const entry = { id: 1n, person_id: 1n, person_name: "Thong", job_id: 5n, place_id: 2n, started_at_ns: 1_000_000_000_000_000n, offline: false, forgotten: false };
  return {
    ...api,
    my_time: async () => ({
      __kind__: "Ok",
      Ok: { in_directory: true, places: [{ job_id: 5n, place_id: 2n, tag_required: false, check: "Off" }], recent: [], passkeys: [], open: open ? entry : undefined },
    }),
  } as unknown as Api;
}

test("an owner who works shifts switches between Business and My work", async () => {
  renderApp({ api: withJob([RoleKey.Owner], true) });
  const sw = await screen.findByRole("navigation", { name: "Business or my work" });
  expect(within(sw).getByRole("link", { name: "Business" })).toHaveAttribute("aria-current", "page");
  expect(await screen.findByText("Open My work to clock out.")).toBeInTheDocument();
  fireEvent.click(within(sw).getByRole("link", { name: "My work" }));
  const mine = await screen.findByRole("link", { name: "My work", current: "page" });
  expect(mine).toBeInTheDocument();
  expect(localStorage.getItem("bos.side")).toBe("mine");
});

test("an owner without a job still gets the switch (0101), a manager without one doesn't", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) });
  expect(await screen.findByRole("navigation", { name: "Business or my work" })).toBeInTheDocument();
  cleanup();
  renderApp({ api: fakeApi([RoleKey.LocationManager]) });
  await screen.findByRole("navigation", { name: "Main menu" });
  await screen.findByRole("heading", { level: 1 });
  expect(screen.queryByRole("navigation", { name: "Business or my work" })).not.toBeInTheDocument();
});

test("the app opens on My work when it was used last", async () => {
  const value: Auth = { state: "signed-in", principal: me.toText(), signIn: vi.fn(), signOut: vi.fn(), api: withJob([RoleKey.Owner]) };
  localStorage.clear();
  localStorage.setItem("bos.side", "mine");
  const router = makeRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AuthValueProvider value={value}>
        <RouterProvider router={router} />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("link", { name: "My work", current: "page" })).toBeInTheDocument();
  expect(router.state.location.pathname).toBe("/today");
});
