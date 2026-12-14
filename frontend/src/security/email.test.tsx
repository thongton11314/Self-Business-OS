import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { MyEmailView } from "../bindings/organization/organization";
import { takeConfirmCode } from "../pages/ConfirmEmailPage";
import { EmailConfirmView } from "./EmailConfirm";

const okRes = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function show(status: MyEmailView) {
  const api = { send_email_confirmation: vi.fn(async () => okRes(1n)) };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <EmailConfirmView api={api as never} status={status} />
    </QueryClientProvider>,
  );
  return api;
}

beforeEach(() => sessionStorage.clear());

test("suggests the work email and sends a link to the address typed", async () => {
  const api = show({ work_email: "thong@example.com" });
  const box = screen.getByLabelText("Email address") as HTMLInputElement;
  expect(box.value).toBe("thong@example.com");
  fireEvent.change(box, { target: { value: " me@example.com " } });
  fireEvent.click(screen.getByRole("button", { name: "Send confirmation link" }));
  await waitFor(() => expect(api.send_email_confirmation).toHaveBeenCalledWith("me@example.com", window.location.origin));
});

test("a confirmed email is shown, with a way to confirm another", () => {
  show({ confirmed: "me@example.com" });
  expect(screen.getByText(/Confirmed: me@example.com/)).toBeTruthy();
  expect(screen.queryByLabelText("Email address")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Confirm a different email" }));
  expect(screen.getByLabelText("Email address")).toBeTruthy();
});

test("a link waiting to be opened says where it went", () => {
  show({ pending: "me@example.com", link_expires_at_ns: 1n });
  expect(screen.getByRole("status").textContent).toContain("me@example.com");
});

test("the code is read from the link's fragment and removed from the address bar", () => {
  const code = "ab".repeat(32);
  history.replaceState(null, "", `/confirm-email#${code}`);
  expect(takeConfirmCode()).toBe(code);
  expect(window.location.hash).toBe("");
  // Still there if the page reloads during sign-in.
  expect(takeConfirmCode()).toBe(code);
});
