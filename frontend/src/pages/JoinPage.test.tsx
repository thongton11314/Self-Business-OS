import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import type { Api } from "../api/organization";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { RoleKey } from "../bindings/organization/organization";
import { makeRouter } from "../router";
import { joinWay, takeJoinCode } from "./JoinPage";

const CODE = "ab".repeat(32);

function renderJoin(api: Partial<Api>, state: Auth["state"] = "signed-in") {
  sessionStorage.clear();
  window.history.replaceState(null, "", `/join#${CODE}`);
  const value: Auth = { state, principal: "aaaaa-aa", signIn: vi.fn(), signOut: vi.fn(), api: api as Api };
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AuthValueProvider value={value}>
        <RouterProvider router={makeRouter(createMemoryHistory({ initialEntries: ["/join"] }))} />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
}

test("the code is taken from the link fragment and kept for this tab", () => {
  sessionStorage.clear();
  window.history.replaceState(null, "", `/join#${CODE}`);
  expect(takeJoinCode()).toBe(CODE);
  expect(window.location.hash).toBe("");
  expect(takeJoinCode()).toBe(CODE);
});

test("a provider suffix on the link picks the sign-in button; anything else is ignored", () => {
  sessionStorage.clear();
  window.history.replaceState(null, "", `/join#${CODE}.google`);
  expect(takeJoinCode()).toBe(CODE);
  expect(joinWay()).toBe("google");
  window.history.replaceState(null, "", `/join#${CODE}.passkey`);
  takeJoinCode();
  expect(joinWay()).toBeUndefined();
  window.history.replaceState(null, "", `/join#${CODE}.evil`);
  takeJoinCode();
  expect(joinWay()).toBeUndefined();
});

test("signed out: asks to sign in to accept", async () => {
  renderJoin({}, "signed-out");
  expect(await screen.findByText("Join your team")).toBeInTheDocument();
});

test("signed in: redeems and welcomes the person", async () => {
  const redeem = vi.fn(async () => ({
    __kind__: "Ok" as const,
    Ok: { role: RoleKey.Staff, node_id: 3n, place: "Location 1", organization: "Sample Org", starts_at_ns: 0n },
  }));
  renderJoin({ redeem_invite: redeem });
  expect(await screen.findByText("Welcome to Sample Org")).toBeInTheDocument();
  expect(screen.getByText("Location 1")).toBeInTheDocument();
  expect(redeem).toHaveBeenCalledWith(CODE);
});

test("an expired invite shows a clear message and nothing else", async () => {
  renderJoin({
    redeem_invite: async () => ({
      __kind__: "Err" as const,
      Err: { __kind__: "Invalid" as const, Invalid: "this invite has expired; ask the person who invited you for a new one" },
    }),
  });
  expect(await screen.findByText("This invite can't be used")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("This invite has expired");
});
