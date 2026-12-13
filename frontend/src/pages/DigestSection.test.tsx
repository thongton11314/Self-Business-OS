import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { DigestForm, hourLabel } from "./DigestSection";

test("hours read as a clock", () => {
  expect([hourLabel(0), hourLabel(7), hourLabel(12), hourLabel(19)]).toEqual(["12:00 AM", "7:00 AM", "12:00 PM", "7:00 PM"]);
});

test("an admin moves the digest to Tuesday 8 AM", async () => {
  const digest_settings = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: { enabled: true, weekday: 0, hour: 7 } }));
  const set_digest_settings = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <DigestForm api={{ digest_settings, set_digest_settings } as never} origin="https://app.icp0.io" />
    </QueryClientProvider>,
  );
  expect(await screen.findByLabelText("Day")).toHaveValue("0");
  fireEvent.change(screen.getByLabelText("Day"), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText("Time"), { target: { value: "8" } });
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() => expect(set_digest_settings).toHaveBeenCalledWith({ enabled: true, weekday: 1, hour: 8 }, "https://app.icp0.io"));
  expect(await screen.findByText(/Tuesday at 8:00 AM/)).toBeInTheDocument();
});
