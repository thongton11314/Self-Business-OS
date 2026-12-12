import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { Api } from "./api/organization";
import { AuthValueProvider, type Auth } from "./auth/auth";
import { AccessMode, NodeKindKey, RoleKey, type GrantView } from "./bindings/organization/organization";
import { makeRouter } from "./router";

const me = Principal.fromText("aaaaa-aa");

function fakeApi(roles: RoleKey[]): Api {
  const grants: GrantView[] = roles.map((role, i) => ({
    id: BigInt(i + 1),
    principal: me,
    role,
    node_id: 1n,
    mode: AccessMode.Operate,
    valid_from_ns: 0n,
  }));
  return {
    whoami: async () => ({ __kind__: "Ok", Ok: { principal: me, grants } }),
    list_nodes: async () => ({
      __kind__: "Ok",
      Ok: [{ id: 1n, name: "Sample Org", kind: NodeKindKey.Organization, time_zone: "America/Chicago", archived: false }],
    }),
    time_zones: async () => ["America/Chicago"],
    redeem_owner_invite: async () => ({ __kind__: "Ok", Ok: 1n }),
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

const items = (nav: HTMLElement) => within(nav).getAllByRole("link").map((a) => a.textContent);

test("signed out: the sign-in screen", async () => {
  renderApp({ state: "signed-out" });
  expect(await screen.findByRole("button", { name: "Sign in with Internet Identity" })).toBeInTheDocument();
});

test("a principal with no grant is denied", async () => {
  renderApp({ api: fakeApi([]) });
  expect(await screen.findByRole("heading", { name: "No access yet" })).toBeInTheDocument();
  expect(screen.getByText(me.toText())).toBeInTheDocument();
  expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
});

test("staff get Time, Expenses, Ask, Tasks, Me on the bottom bar and land on Time", async () => {
  renderApp({ api: fakeApi([RoleKey.Staff]) });
  const bar = await screen.findByRole("navigation", { name: "Bottom bar" });
  expect(items(bar)).toEqual(["Time", "Expenses", "Ask", "Tasks", "Me"]);
  expect(await screen.findByRole("heading", { name: "Time" })).toBeInTheDocument();
});

test("the owner's desktop menu", async () => {
  renderApp({ api: fakeApi([RoleKey.Owner]) });
  const menu = await screen.findByRole("navigation", { name: "Main menu" });
  expect(items(menu)).toEqual(["Home", "Insights", "Locations", "Sales", "Tasks", "Reports", "Admin"]);
  expect(items(screen.getByRole("navigation", { name: "Bottom bar" }))).toEqual(["Home", "Tasks", "Ask", "Reports", "More"]);
  expect(await screen.findByRole("combobox", { name: "Scope" })).toHaveDisplayValue("Sample Org");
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
