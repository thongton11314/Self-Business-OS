import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { shortId, SignInId } from "./names";

const ID = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";

afterEach(() => vi.restoreAllMocks());

test("shows the full sign-in ID and copies it (#692)", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  render(<SignInId principal={ID} />);
  expect(screen.getByTestId("sign-in-id")).toHaveTextContent(ID);
  const copy = screen.getByRole("button", { name: `Copy the sign-in ID ${shortId(ID)}` });
  expect(copy).toHaveTextContent("Copy ID");
  await act(async () => {
    fireEvent.click(copy);
  });
  expect(writeText).toHaveBeenCalledWith(ID);
  expect(copy).toHaveTextContent("Copied");
});

test("without clipboard access the ID stays on screen to select", async () => {
  Object.defineProperty(navigator, "clipboard", { value: { writeText: vi.fn().mockRejectedValue(new Error("denied")) }, configurable: true });
  render(<SignInId principal={ID} />);
  await act(async () => {
    fireEvent.click(screen.getByRole("button"));
  });
  expect(screen.getByRole("button")).toHaveTextContent("Copy ID");
  expect(screen.getByTestId("sign-in-id")).toHaveTextContent(ID);
});
