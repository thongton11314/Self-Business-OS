import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { takeMoveCode } from "../pages/MoveSignInPage";
import { MoveSignIn } from "./SignInMove";

const SAM = "2vxsx-fae";
const LINK = `https://app.icp0.io/move-sign-in#${"cd".repeat(32)}`;

function show(result: unknown) {
  const api = { start_sign_in_move: vi.fn(async () => result) };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MoveSignIn api={api as never} principal={SAM} name="Sam" />
    </QueryClientProvider>,
  );
  return api;
}

beforeEach(() => sessionStorage.clear());

test("New device makes a link the owner can text, copy or show", async () => {
  const api = show({ __kind__: "Ok", Ok: { link: LINK, expires_at_ns: 1n, emailed_to: "sam@example.com" } });
  fireEvent.click(screen.getByRole("button", { name: "New device" }));
  await waitFor(() => expect(api.start_sign_in_move).toHaveBeenCalled());
  expect(await screen.findByText("Move link for Sam")).toBeTruthy();
  expect(screen.getByText(/emailed it to sam@example.com/)).toBeTruthy();
  const sms = screen.getByRole("link", { name: "Send by text" }).getAttribute("href")!;
  expect(decodeURIComponent(sms)).toContain(LINK);
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.getByRole("button", { name: "New device" })).toBeTruthy();
});

test("a refusal is shown on the row", async () => {
  show({ __kind__: "Err", Err: { __kind__: "Invalid", Invalid: "this sign-in has no access to move" } });
  fireEvent.click(screen.getByRole("button", { name: "New device" }));
  expect((await screen.findByRole("alert")).textContent).toContain("no access to move");
});

test("the move code is read from the link's fragment and kept for this tab", () => {
  const code = "ef".repeat(32);
  history.replaceState(null, "", `/move-sign-in#${code}`);
  expect(takeMoveCode()).toBe(code);
  expect(window.location.hash).toBe("");
  expect(takeMoveCode()).toBe(code);
});
