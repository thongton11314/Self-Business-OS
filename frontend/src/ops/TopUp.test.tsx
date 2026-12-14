import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Principal } from "@icp-sdk/core/principal";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { TopUpEventKind, type TopUpView } from "../bindings/organization/organization";
import { icp, parseIcp, TopUpForm } from "./TopUp";

const view: TopUpView = {
  settings: { enabled: false, threshold_days: 60, amount_e8s: 50_000_000n, monthly_limit_e8s: 100_000_000n },
  account: Principal.fromText("xp3jw-ot777-77777-aaaaa-cai"),
  spent_this_month_e8s: 50_000_000n,
  history: [{ at_ns: 1_797_000_000_000_000_000n, kind: TopUpEventKind.Done, amount_e8s: 50_000_000n, cycles: 1_620_000_000_000n, block_index: 41n, reason: "" }],
};

const wrap = (ui: React.ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{ui}</QueryClientProvider>);

test("ICP amounts round-trip", () => {
  expect(icp(50_000_000n)).toBe("0.50 ICP");
  expect(parseIcp("1.25")).toBe(125_000_000n);
  expect(parseIcp("abc")).toBeUndefined();
  expect(parseIcp("0.123456789")).toBeUndefined();
});

test("shows the account and history, and saves the owner's settings", async () => {
  const save_cycle_topup = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  wrap(<TopUpForm api={{ save_cycle_topup }} view={view} />);
  expect(screen.getByText("xp3jw-ot777-77777-aaaaa-cai")).toBeInTheDocument();
  expect(screen.getByText(/automatic/)).toBeInTheDocument();
  expect(screen.getByText("0.50 ICP → 1.62T")).toBeInTheDocument();
  expect(screen.getByText("This month: 0.50 ICP of 1.00 ICP.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Off" }));
  expect(screen.getByText(/asks for the code from your authenticator app/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Monthly limit (ICP)"), { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Save settings" }));
  await waitFor(() => expect(save_cycle_topup).toHaveBeenCalledWith({ enabled: true, threshold_days: 60, amount_e8s: 50_000_000n, monthly_limit_e8s: 200_000_000n }));
});

test("a bad number is caught before saving", () => {
  const save_cycle_topup = vi.fn();
  wrap(<TopUpForm api={{ save_cycle_topup }} view={view} />);
  fireEvent.change(screen.getByLabelText("Each top-up (ICP)"), { target: { value: "half" } });
  fireEvent.click(screen.getByRole("button", { name: "Save settings" }));
  expect(screen.getByText(/whole number/)).toBeInTheDocument();
  expect(save_cycle_topup).not.toHaveBeenCalled();
});
