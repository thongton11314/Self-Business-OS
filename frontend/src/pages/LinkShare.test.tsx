import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { LinkShare, smsHref } from "./LinkShare";

const LINK = "https://app.icp0.io/join#abc";

afterEach(() => {
  // @ts-expect-error test cleanup of a browser-only API
  delete navigator.share;
});

test("the text message link carries the number and the encoded message", () => {
  expect(smsHref("+1 (555) 123-4567", "Hi & join: x")).toBe("sms:+15551234567?&body=Hi%20%26%20join%3A%20x");
  expect(smsHref("", "x")).toBe("sms:?&body=x");
});

test("Send by text fills in the invite message and the typed number", () => {
  render(<LinkShare link={LINK} message="invite.smsBody" />);
  fireEvent.change(screen.getByLabelText("Their phone number (optional)"), { target: { value: "555 0100" } });
  const a = screen.getByRole("link", { name: "Send by text" });
  const href = a.getAttribute("href")!;
  expect(href.startsWith("sms:5550100?&body=")).toBe(true);
  expect(decodeURIComponent(href)).toContain(LINK);
  // No share sheet in this browser, so no Share button.
  expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
});

test("Share opens the phone's share sheet where there is one", () => {
  const share = vi.fn(async () => undefined);
  Object.defineProperty(navigator, "share", { value: share, configurable: true });
  render(<LinkShare link={LINK} message="invite.smsBody" />);
  fireEvent.click(screen.getByRole("button", { name: "Share" }));
  expect(share).toHaveBeenCalledWith({ text: expect.stringContaining(LINK) });
});
