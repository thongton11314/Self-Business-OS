import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import type { Api } from "../api/organization";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { RoleKey } from "../bindings/organization/organization";
import { makeRouter } from "../router";
import { joinWay, takeJoinCode } from "./JoinPage";

const CODE = "ab".repeat(32);

function renderJoin(api: Partial<Api>, state: Auth["state"] = "signed-in", extra: Partial<Auth> = {}, hash = CODE) {
  sessionStorage.clear();
  window.history.replaceState(null, "", `/join#${hash}`);
  const value: Auth = { state, principal: "aaaaa-aa", signIn: vi.fn(), signOut: vi.fn(), api: api as Api, ...extra };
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
  expect(screen.getByText(/You don't need to create an account anywhere else/)).toBeInTheDocument();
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

test("the wrong account is asked to continue with the invited email's provider, then joins", async () => {
  const replies = [
    { __kind__: "Err" as const, Err: { __kind__: "Denied" as const, Denied: "this invite is for ne…@gmail.com; continue with the Google, Apple or Microsoft account for that email to accept it" } },
    { __kind__: "Ok" as const, Ok: { role: RoleKey.Staff, node_id: 3n, place: "Location 1", organization: "Sample Org", starts_at_ns: 0n } },
  ];
  const redeem = vi.fn(async () => replies.shift()!);
  const shareEmail = vi.fn(async () => undefined);
  renderJoin({ redeem_invite: redeem as never }, "signed-in", { shareEmail }, `${CODE}.google`);
  expect(await screen.findByText("Use the invited account")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("This invite is for ne…@gmail.com");
  const buttons = screen.getAllByRole("button", { name: /^Continue with/ });
  expect(buttons[0]).toHaveTextContent("Continue with Google");
  buttons[0].click();
  expect(await screen.findByText("Welcome to Sample Org")).toBeInTheDocument();
  expect(shareEmail).toHaveBeenCalledWith("google");
  expect(redeem).toHaveBeenCalledTimes(2);
});

test("a link with no email says the inviter lets the person in", async () => {
  const redeem = vi.fn(async () => ({
    __kind__: "Ok" as const,
    Ok: { role: RoleKey.Staff, node_id: 3n, place: "Location 1", organization: "Sample Org", starts_at_ns: 0n, waiting: true },
  }));
  renderJoin({ redeem_invite: redeem });
  expect(await screen.findByText("You're almost in")).toBeInTheDocument();
  expect(screen.getByText(/needs to let you in/)).toBeInTheDocument();
});

test("signed out on a join link: provider sign-in also shares the verified email", async () => {
  const signIn = vi.fn(async () => undefined);
  renderJoin({}, "signed-out", { signIn }, `${CODE}.google`);
  (await screen.findByRole("button", { name: /Continue with Google/ })).click();
  expect(signIn).toHaveBeenCalledWith("google", { shareEmail: true });
});

test("someone already on the team is told an invite can't add a second role", async () => {
  renderJoin({
    redeem_invite: async () => ({
      __kind__: "Err" as const,
      Err: {
        __kind__: "Denied" as const,
        Denied: "you already work here as Staff at Austin; an invite can't add a second role, so nothing was changed. Ask the person who invited you to change your role instead",
      },
    }),
  });
  expect(await screen.findByRole("heading", { name: "You're already on the team" })).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("You already work here as Staff at Austin");
  expect(screen.getByRole("button", { name: "Sign out and use another account" })).toBeInTheDocument();
});

test("the owner opening an invite is told they already own the business", async () => {
  renderJoin({
    redeem_invite: async () => ({
      __kind__: "Err" as const,
      Err: { __kind__: "Denied" as const, Denied: "you already own this business, so an invite can't add a role; nothing was changed" },
    }),
  });
  expect(await screen.findByRole("heading", { name: "You already own this business" })).toBeInTheDocument();
});
