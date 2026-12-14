import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { RoleKey } from "../bindings/organization/organization";
import { ok } from "../api/organization";
import { base32, CODE_EVENT, codeNeed, otpauthUrl } from "./codeEvents";
import { CodePromptView } from "./CodePrompt";
import { CodeSetupView } from "./CodeSetup";
import { CodeRequirementsScreen } from "./CodeRequirements";

const Ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
function wrap(ui: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

test("base32 and the otpauth link match RFC 4648 and authenticator apps", () => {
  expect(base32(new TextEncoder().encode("foobar"))).toBe("MZXW6YTBOI");
  expect(base32(new TextEncoder().encode("12345678901234567890"))).toBe("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
  const url = otpauthUrl(new Uint8Array(20), "abc");
  expect(url).toBe("otpauth://totp/Business%20OS%3Aabc?secret=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&issuer=Business%20OS&algorithm=SHA1&digits=6&period=30");
});

test("a refusal that needs a code asks the shell for one", () => {
  expect(codeNeed("code-required: enter the code")).toBe("code");
  expect(codeNeed("code-setup-required: set it up")).toBe("setup");
  expect(codeNeed("only the owner")).toBeUndefined();
  const heard = vi.fn();
  window.addEventListener(CODE_EVENT, heard);
  expect(() => ok({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "code-required: enter the code" } })).toThrow();
  expect(heard).toHaveBeenCalledTimes(1);
  expect(() => ok({ __kind__: "Err", Err: { __kind__: "Denied", Denied: "nope" } })).toThrow();
  expect(heard).toHaveBeenCalledTimes(1);
  window.removeEventListener(CODE_EVENT, heard);
});

test("the prompt confirms a code and says when it's wrong", async () => {
  const confirm_code = vi.fn().mockResolvedValueOnce(Ok(false)).mockResolvedValueOnce(Ok(true));
  wrap(<CodePromptView need="code" api={{ confirm_code }} onClose={() => {}} />);
  const box = screen.getByLabelText("6-digit code");
  fireEvent.change(box, { target: { value: "12a3456" } });
  expect(box).toHaveValue("123456");
  fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
  expect(await screen.findByText(/didn't match/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
  expect(await screen.findByText(/Code confirmed/)).toBeInTheDocument();
  expect(confirm_code).toHaveBeenCalledWith("123456");
});

test("setup shows a QR code and sends the secret with the first code", async () => {
  const finish_code_setup = vi.fn().mockResolvedValue(Ok(null));
  wrap(<CodeSetupView api={{ finish_code_setup }} status={{ enrolled: false, required: true }} account="me" />);
  expect(screen.getByText(/requires an authenticator app/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Set up authenticator app" }));
  expect(screen.getByAltText("QR code for your authenticator app")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("6-digit code"), { target: { value: "654321" } });
  fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
  await waitFor(() => expect(finish_code_setup).toHaveBeenCalled());
  const [secret, code] = finish_code_setup.mock.calls[0];
  expect(secret).toHaveLength(20);
  expect(code).toBe("654321");
});

test("requirements toggle per role; only the owner changes the Owner role", async () => {
  const set_code_requirement = vi.fn().mockResolvedValue(Ok(0n));
  wrap(
    <CodeRequirementsScreen
      api={{ set_code_requirement }}
      view={{ required: [RoleKey.Admin], pending_off: [{ role: RoleKey.HrManager, effective_from_ns: 1_800_000_000_000_000_000n }] }}
      isOwner={false}
    />,
  );
  const boxes = screen.getAllByRole("checkbox");
  expect(boxes[0]).toBeDisabled(); // Owner
  expect(boxes[1]).toBeChecked(); // Admin
  expect(screen.getByText(/Turns off/)).toBeInTheDocument();
  fireEvent.click(boxes[1]);
  await waitFor(() => expect(set_code_requirement).toHaveBeenCalledWith(RoleKey.Admin, false));
});
