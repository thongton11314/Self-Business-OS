import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { takeMoveCode } from "../pages/MoveSignInPage";
import { HeldMoves, MoveSignIn } from "./SignInMove";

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

test("held moves list the new sign-in's ending and are let in (0099)", async () => {
  const api = {
    held_sign_in_moves: vi.fn(async () => ({
      __kind__: "Ok",
      Ok: [{ id: 4n, name: "Sam", to: (await import("@icp-sdk/core/principal")).Principal.fromText("2vxsx-fae"), held_at_ns: 0n, started_by: "Thong" }],
    })),
    let_in_sign_in_move: vi.fn(async () => ({ __kind__: "Ok", Ok: { organization: "Org", grants: 1, waiting: 0, held: false } })),
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <HeldMoves api={api as never} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Sam: new sign-in ends in sxfae (move started by Thong)")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Let in" }));
  await waitFor(() => expect(api.let_in_sign_in_move).toHaveBeenCalledWith(4n));
});
