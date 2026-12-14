// #394: joining with a provider asks for its verified email in the same
// sign-in window and hands the signed bundle to the canister once.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";

const calls: { signIn: string[]; attributes: { keys: string[] }[] } = { signIn: [], attributes: [] };
const identity = { getPrincipal: () => ({ toText: () => "aaaaa-aa" }) };

vi.mock("@icp-sdk/auth/client", async (orig) => {
  const real: object = await orig();
  class FakeClient {
    #signedIn = false;
    constructor(readonly opts: { openIdProvider?: string }) {}
    ready = async () => undefined;
    isAuthenticated = () => this.#signedIn;
    getIdentity = async () => identity;
    subscribe = () => () => undefined;
    signIn = async () => {
      calls.signIn.push(this.opts.openIdProvider ?? "passkey");
      this.#signedIn = true;
      return identity;
    };
    signOut = async () => undefined;
    requestAttributes = async (p: { keys: string[]; nonce: () => Promise<Uint8Array> }) => {
      await p.nonce();
      calls.attributes.push({ keys: p.keys });
      return { data: new Uint8Array([1]), signature: new Uint8Array([2]) };
    };
  }
  return { ...real, AuthClient: FakeClient };
});
const finish = vi.fn(async () => undefined);
vi.mock("./attributes", async (orig) => {
  const real: object = await orig();
  return { ...real, nonce: async () => new Uint8Array(32), finish: (...a: unknown[]) => finish(...(a as [])) };
});
vi.mock("../api/organization", async (orig) => {
  const real: object = await orig();
  return { ...real, organizationApi: async () => ({}) };
});

import { AuthProvider, useAuth } from "./auth";

function Probe({ share }: { share: boolean }) {
  const a = useAuth();
  return (
    <div>
      <p>state:{a.state}</p>
      <button onClick={() => void a.signIn("google", share ? { shareEmail: true } : undefined)}>google</button>
      <button onClick={() => void a.signIn("passkey", { shareEmail: true })}>passkey</button>
    </div>
  );
}

function renderProbe(share: boolean) {
  calls.signIn = [];
  calls.attributes = [];
  finish.mockClear();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AuthProvider>
        <Probe share={share} />
      </AuthProvider>
    </QueryClientProvider>,
  );
}

test("joining with Google asks for its verified email and finishes with the canister", async () => {
  renderProbe(true);
  await screen.findByText("state:signed-out");
  await act(async () => screen.getByText("google").click());
  await screen.findByText("state:signed-in");
  expect(calls.signIn).toEqual(["google"]);
  expect(calls.attributes).toEqual([{ keys: ["openid:https://accounts.google.com:verified_email"] }]);
  expect(finish).toHaveBeenCalledTimes(1);
});

test("an everyday sign-in, or a passkey, asks for nothing more", async () => {
  renderProbe(false);
  await screen.findByText("state:signed-out");
  await act(async () => screen.getByText("google").click());
  await act(async () => screen.getByText("passkey").click());
  expect(calls.attributes).toEqual([]);
  expect(finish).not.toHaveBeenCalled();
});
