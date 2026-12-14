import { fireEvent, render, screen } from "@testing-library/react";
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
  for (const name of ["Continue with Google", "Continue with Apple", "Continue with Microsoft", "Use my phone's face or fingerprint"]) {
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
});
