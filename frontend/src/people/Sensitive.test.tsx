import { MasterPublicKey, IbeCiphertext } from "@dfinity/vetkeys";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { NodeKindKey, type NodeView, type SealedView } from "../bindings/organization/organization";
import { payText, resealAll, Sensitive, toCents, type Vault } from "./Sensitive";
import { forgetKeys, hrIdentity, personIdentity, seal } from "./vault";

function wrap(ui: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}
const Ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const company = { id: 2n, name: "Company A", kind: NodeKindKey.LegalEntity } as unknown as NodeView;
const enc = (s: string) => new TextEncoder().encode(s);

/** A stand-in for the browser crypto: "ciphertext" is JSON tagged with its identity. */
function fakeVault(): Vault & { keys: unknown[] } {
  const keys: unknown[] = [];
  return {
    keys,
    seal: async (_api, identity, f) => enc(new TextDecoder().decode(identity) + "|" + JSON.stringify(f)),
    key: async (_api, target) => {
      keys.push(target);
      return { vetKey: target === "me" ? "me" : `hr:${target.company}:v${target.version ?? 2}`, version: 2 };
    },
    open: ((vetKey: string, ct: Uint8Array) => {
      const [id, json] = new TextDecoder().decode(ct).split("|");
      const want = vetKey === "me" ? id.startsWith("person:") : id === vetKey;
      if (!want) throw new Error("wrong key");
      return JSON.parse(json);
    }) as Vault["open"],
  };
}

const row = (over: Partial<SealedView> = {}): SealedView => ({
  person_id: 7n,
  company_id: 2n,
  hr_version: 1,
  hr_ciphertext: enc('hr:2:v1|{"pay_cents":2550,"pay_per":"hour","date_of_birth":"1990-04-02","home_address":"1 Main St"}'),
  updated_at_ns: 1n,
  hr_can_open: true,
  ...over,
});

test("identities match the canister's", () => {
  expect(new TextDecoder().decode(hrIdentity(12n, 3))).toBe("hr:12:v3");
  expect(new TextDecoder().decode(personIdentity(7n))).toBe("person:7");
});

test("pay reads as money and parses to cents", () => {
  expect(payText({ pay_cents: 2550, pay_per: "hour" })).toBe("$25.50 per hour");
  expect(payText({})).toBe("—");
  expect(toCents("$52,000")).toBe(5_200_000);
  expect(toCents("12.345")).toBeUndefined();
});

test("real sealing produces a vetKeys IBE ciphertext", async () => {
  forgetKeys();
  const dpk = MasterPublicKey.productionKey().deriveCanisterKey(new Uint8Array(10)).deriveSubKey(enc("business-os/people-sensitive/v1"));
  const api = { sensitive_public_key: vi.fn().mockResolvedValue(Ok({ public_key: dpk.publicKeyBytes() })), sensitive_key: vi.fn() };
  const ct = await seal(api, hrIdentity(2n, 1), { date_of_birth: "1990-04-02" });
  expect(IbeCiphertext.deserialize(ct).serialize()).toEqual(ct);
  expect(api.sensitive_key).not.toHaveBeenCalled();
  forgetKeys();
});

test("HR opens the details with the company key and saves both copies", async () => {
  const vault = fakeVault();
  const api = {
    person_sensitive: vi.fn().mockResolvedValue(Ok([row()])),
    save_person_sensitive: vi.fn().mockResolvedValue(Ok(null)),
    hr_key_version: vi.fn().mockResolvedValue(Ok(1)),
    sensitive_public_key: vi.fn(),
    sensitive_key: vi.fn(),
  };
  wrap(<Sensitive api={api} personId={7n} companies={[company]} canEdit vault={vault} />);
  fireEvent.click(screen.getByRole("button", { name: "Show private details" }));
  expect(await screen.findByText("$25.50 per hour")).toBeInTheDocument();
  expect(vault.keys).toEqual([{ company: 2n, version: 1 }]);
  fireEvent.click(screen.getByRole("button", { name: "Change" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Pay amount" }), { target: { value: "27.00" } });
  fireEvent.click(screen.getByRole("button", { name: "Save encrypted" }));
  await waitFor(() => expect(api.save_person_sensitive).toHaveBeenCalled());
  const req = api.save_person_sensitive.mock.calls[0][0];
  expect(new TextDecoder().decode(req.hr_ciphertext)).toMatch(/^hr:2:v1\|.*"pay_cents":2700/);
  expect(new TextDecoder().decode(req.self_ciphertext)).toMatch(/^person:7\|/);
});

test("a manager without HR sees the details exist, but nothing opens", async () => {
  const vault = fakeVault();
  const api = {
    person_sensitive: vi.fn().mockResolvedValue(Ok([row({ hr_can_open: false })])),
    save_person_sensitive: vi.fn(),
    hr_key_version: vi.fn(),
    sensitive_public_key: vi.fn(),
    sensitive_key: vi.fn(),
  };
  wrap(<Sensitive api={api} personId={7n} companies={[company]} vault={vault} />);
  fireEvent.click(screen.getByRole("button", { name: "Show private details" }));
  expect(await screen.findByText(/Recorded and encrypted/)).toBeInTheDocument();
  expect(vault.keys).toEqual([]);
  expect(screen.queryByRole("button", { name: "Change" })).not.toBeInTheDocument();
});

test("the person opens their own copy with their own key and can't change it", async () => {
  const vault = fakeVault();
  const own = enc('person:7|{"date_of_birth":"1990-04-02"}');
  const api = {
    person_sensitive: vi.fn().mockResolvedValue(Ok([row({ hr_can_open: false, self_ciphertext: own })])),
    save_person_sensitive: vi.fn(),
    hr_key_version: vi.fn(),
    sensitive_public_key: vi.fn(),
    sensitive_key: vi.fn(),
  };
  wrap(<Sensitive api={api} personId={7n} companies={[company]} mine vault={vault} />);
  fireEvent.click(screen.getByRole("button", { name: "Show private details" }));
  expect(await screen.findByText("1990-04-02")).toBeInTheDocument();
  expect(vault.keys).toEqual(["me"]);
  expect(screen.queryByRole("button", { name: /Change|Add/ })).not.toBeInTheDocument();
});

test("rotation re-seals old records to the new key", async () => {
  const vault = fakeVault();
  const api = {
    rotate_hr_key: vi.fn(),
    hr_key_version: vi.fn().mockResolvedValue(Ok(2)),
    stale_sensitive: vi
      .fn()
      .mockResolvedValueOnce(Ok([row()]))
      .mockResolvedValueOnce(Ok([])),
    reseal_person_sensitive: vi.fn().mockResolvedValue(Ok(null)),
    sensitive_public_key: vi.fn(),
    sensitive_key: vi.fn(),
  };
  expect(await resealAll(api, 2n, vault)).toBe(1);
  const [person, co, version, ct] = api.reseal_person_sensitive.mock.calls[0];
  expect([person, co, version]).toEqual([7n, 2n, 2]);
  expect(new TextDecoder().decode(ct)).toMatch(/^hr:2:v2\|.*"pay_cents":2550/);
});
