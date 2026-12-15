import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { lastWay, rememberWay } from "../auth/ways";
import { SignInPage } from "./SignInPage";

function renderPage(props: Parameters<typeof SignInPage>[0] = {}, signIn = vi.fn(async () => undefined)) {
  const value: Auth = { state: "signed-out", signIn, signOut: vi.fn() };
  render(
    <AuthValueProvider value={value}>
      <SignInPage {...props} />
    </AuthValueProvider>,
  );
  return signIn;
}

beforeEach(() => localStorage.clear());

test("a first visit lists every way, and each signs in that way", () => {
  const signIn = renderPage();
  for (const name of ["Continue with Google", "Continue with Apple", "Continue with Microsoft", "I joined with a passkey"]) {
    expect(screen.getByRole("button", { name: new RegExp(name) })).toBeInTheDocument();
  }
  fireEvent.click(screen.getByRole("button", { name: /Continue with Apple/ }));
  expect(signIn).toHaveBeenCalledWith("apple");
});

test("the way this device used last is the one big button", () => {
  rememberWay("google");
  const signIn = renderPage();
  expect(screen.getByText("You used this last time on this device.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Continue with Apple/ })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Continue with Google" }));
  expect(signIn).toHaveBeenCalledWith("google");
  fireEvent.click(screen.getByRole("button", { name: "Use another way" }));
  expect(screen.getByRole("button", { name: /Continue with Microsoft/ })).toBeInTheDocument();
});

test("an invite's provider wins over the last way and says why", () => {
  rememberWay("passkey");
  renderPage({ suggested: "microsoft" });
  expect(screen.getByRole("button", { name: "Continue with Microsoft" })).toBeInTheDocument();
  expect(screen.getByText("Your invite went to a Microsoft account.")).toBeInTheDocument();
});

test("a passkey is a small link, the big button only where it was used last, and never offered when joining (#421)", () => {
  const signIn = renderPage();
  expect(screen.queryByRole("button", { name: /face or fingerprint/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "I joined with a passkey" }));
  expect(signIn).toHaveBeenCalledWith("passkey");
  cleanup();
  rememberWay("passkey");
  renderPage();
  expect(screen.getByRole("button", { name: "Use my phone's face or fingerprint" })).toBeInTheDocument();
  cleanup();
  renderPage({ shareEmail: true });
  expect(screen.queryByRole("button", { name: /passkey|face or fingerprint/ })).toBeNull();
  expect(screen.getByRole("button", { name: /Continue with Google/ })).toBeInTheDocument();
});

test("a closed or failed sign-in says so and changes nothing", async () => {
  renderPage(
    {},
    vi.fn(async () => Promise.reject(new Error("closed"))),
  );
  fireEvent.click(screen.getByRole("button", { name: /Continue with Google/ }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Sign-in didn't finish. Please try again.");
  expect(lastWay()).toBeUndefined();
});

test("Can't sign in? explains the new-device link and that we never ask for codes", () => {
  renderPage();
  fireEvent.click(screen.getByRole("button", { name: "Can't sign in?" }));
  expect(screen.getByText(/new-device link/)).toBeInTheDocument();
  expect(screen.getByText(/never asks for a password/)).toBeInTheDocument();
  expect(screen.getByText(/don't need to create an account anywhere else/)).toBeInTheDocument();
});

test("only the join screen says no other account is needed; plain sign-in stays short (#421)", () => {
  renderPage({ shareEmail: true });
  expect(screen.getByText(/don't need to create an account anywhere else/)).toBeInTheDocument();
});

test("plain sign-in doesn't repeat the join note", () => {
  renderPage();
  expect(screen.queryByText(/don't need to create an account anywhere else/)).toBeNull();
});
