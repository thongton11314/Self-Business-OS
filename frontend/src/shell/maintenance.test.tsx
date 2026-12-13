import { act, render, screen, fireEvent } from "@testing-library/react";
import { MaintenanceNotice, isStoppedError, setMaintenance, watchMaintenance } from "./maintenance";

afterEach(() => act(() => setMaintenance(false)));

test("a stopped or stopping canister is recognized, other errors are not", () => {
  expect(isStoppedError({ code: { rejectErrorCode: "IC0508", rejectMessage: "Canister x is stopped" } })).toBe(true);
  expect(isStoppedError(new Error("Call failed: IC0509 Canister x is stopping"))).toBe(true);
  expect(isStoppedError({ code: { rejectErrorCode: "IC0503", rejectMessage: "Canister trapped" } })).toBe(false);
  expect(isStoppedError(new Error("network down"))).toBe(false);
  expect(isStoppedError(undefined)).toBe(false);
});

test("given canisters are stopped for an upgrade, when a call is rejected, then the notice shows until a call gets through", async () => {
  let stopped = true;
  const api = watchMaintenance({
    whoami: async () => {
      if (stopped) throw Object.assign(new Error("rejected"), { code: { rejectErrorCode: "IC0508", rejectMessage: "Canister is stopped" } });
      return "ok";
    },
  });
  render(<MaintenanceNotice />);
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

  await act(async () => {
    await expect(api.whoami()).rejects.toThrow("rejected");
  });
  expect(screen.getByRole("alertdialog", { name: "Business OS is being updated" })).toBeInTheDocument();

  stopped = false;
  await act(async () => {
    await api.whoami();
  });
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
});

test("other errors don't show the notice, and Try again hides it", async () => {
  const onRetry = vi.fn();
  const api = watchMaintenance({ f: async () => Promise.reject(new Error("bad input")) });
  render(<MaintenanceNotice onRetry={onRetry} />);
  await act(async () => {
    await expect(api.f()).rejects.toThrow();
  });
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

  act(() => setMaintenance(true));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(onRetry).toHaveBeenCalled();
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
});
