// Admin > Integrations (#70): a card per outside service. Keys are pasted once and
// never shown again: the canister returns only the last four characters.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { IntegrationStatus, RoleKey, type ConnectIntegration, type IntegrationCard, type IntegrationsView } from "../bindings/organization/organization";
import { useRoles } from "../shell/Shell";
import { AskSettingsCard } from "../assistant/AskSettings";
import { FeedAccounts } from "./FeedAccounts";
import { PlaidBanks } from "./PlaidBanks";

/** Plain status line for a card. */
export function statusText(card: IntegrationCard, nowMs = Date.now()): string {
  if (!card.connected) return "Not connected";
  const key = card.key_last4 ? ` · key ending ${card.key_last4}` : "";
  if (card.starts_at_ns !== undefined) {
    const at = new Date(Number(card.starts_at_ns / 1_000_000n));
    const hours = Math.max(1, Math.round((at.getTime() - nowMs) / 3_600_000));
    return `Connected${key} · starts in about ${hours} hours (you can cancel by disconnecting)`;
  }
  switch (card.status) {
    case IntegrationStatus.Ok:
      return `Connected${key} · working`;
    case IntegrationStatus.Error:
      return `Connected${key} · problem: ${card.status_detail ?? "the last test failed"}`;
    default:
      return `Connected${key} · not tested yet`;
  }
}

const STEPS: Record<string, string[]> = {
  resend: [
    "Create a free account at resend.com.",
    "Add your domain under Domains and add the DNS records it shows. Wait until it says Verified.",
    "Under API Keys, create a key with Sending access only.",
    "Paste the key and your sender address here, save, then press Test connection.",
  ],
  square: [
    "In the Square Developer Dashboard, create an app on your business's Square account.",
    "Open Credentials, Production, and copy the personal access token (it can read orders and your locations).",
    "Paste it here, save, then press Test connection: it lists your Square locations.",
    "On the Sales screen, Point of sale tab, pick each location's Square location.",
  ],
  "google-maps": [
    "In the Google Cloud console, open your Business OS project and its APIs and services.",
    "Create an API key. Under Application restrictions pick Websites and add this app's address; under API restrictions pick Maps JavaScript API, Places API (New) and Geocoding API.",
    "Under Quotas, cap each of those APIs at about 300 requests a day so the map stays free.",
    "Paste the key here and save, then open Locations to see the map.",
  ],
  "square-sandbox": [
    "For trying things with test data. In the Square Developer Dashboard, open your app's Credentials, Sandbox.",
    "Copy the sandbox access token, paste it here, save, then press Test connection.",
    "It is used only while the live Square card isn't connected.",
  ],
  simplefin: [
    "Sign up at beta-bridge.simplefin.org (about $15 a year) and connect your banks there.",
    "Under Apps, create a new setup token and copy it. It works once.",
    "Paste it here and save. Business OS trades it for a private access address at once and keeps only that.",
    "Bank connections wait 24 hours before the first read. Then, on the Bank screen, Bank feeds tab, link each account.",
  ],
  plaid: [
    "Sign up at dashboard.plaid.com. Its free Trial covers up to 10 banks; asking Plaid for full Production starts billing, so leave that to the owner.",
    "Under Developers, Keys, copy the client id and the Production secret.",
    "Paste them here as client_id:secret and save. The key starts after a 24-hour wait.",
    "Then connect each bank below, and on the Bank screen, Bank feeds tab, link each account.",
  ],
  "plaid-sandbox": [
    "For trying things with Plaid's test banks. In the Plaid dashboard, Developers, Keys, copy the client id and the Sandbox secret.",
    "Paste them here as client_id:secret, save, then press Test connection.",
    "Connect a test bank below (user_good, pass_good). It is used only while the live Plaid card isn't connected.",
  ],
  anthropic: [
    "For Ask Business OS. Sign in at console.anthropic.com with the business's account and add a payment method there.",
    "Under API Keys, create a key just for Business OS.",
    "Paste it here, save, then press Test connection. Questions go to Anthropic with names and contact details replaced.",
    "Then set a monthly spend limit in the Ask Business OS card below: Ask stays paused until you do.",
  ],
};

/** True when a Plaid card is connected and started, so banks can be connected. */
/** True when SimpleFIN or Plaid is connected, so feed accounts can be given to companies. */
export function feedsConnected(view: IntegrationsView): boolean {
  return view.cards.some((c) => (c.service === "simplefin" || c.service.startsWith("plaid")) && c.connected);
}

export function plaidReady(view: IntegrationsView): boolean {
  return view.cards.some((c) => c.service.startsWith("plaid") && c.connected && c.starts_at_ns === undefined);
}

type Actions = {
  connect: (req: ConnectIntegration) => Promise<unknown>;
  test: (service: string) => Promise<unknown>;
  disconnect: (service: string) => Promise<unknown>;
  setAlertAddress: (address: string) => Promise<unknown>;
};

export function IntegrationsPage() {
  const { api, principal } = useAuth();
  const roles = useRoles();
  const qc = useQueryClient();
  const key = ["integrations", principal];
  const page = useQuery({
    queryKey: key,
    enabled: !!api,
    queryFn: async () => ok(await api!.list_integrations()),
  });
  const done = () => qc.invalidateQueries({ queryKey: key });
  const actions: Actions = {
    connect: async (req) => {
      ok(await api!.connect_integration(req));
      await done();
    },
    test: async (s) => {
      ok(await api!.test_integration(s));
      await done();
    },
    disconnect: async (s) => {
      ok(await api!.disconnect_integration(s));
      await done();
    },
    setAlertAddress: async (a) => {
      ok(await api!.set_owner_alert_address(a));
      await done();
    },
  };
  if (page.isPending) return <p>Loading…</p>;
  if (page.isError) {
    return (
      <section>
        <h1 className="text-2xl font-semibold">Integrations</h1>
        <p role="alert" className="mt-2 text-red-700 dark:text-red-400">
          {page.error.message}
        </p>
      </section>
    );
  }
  return (
    <>
      <IntegrationsScreen view={page.data} isOwner={roles.includes(RoleKey.Owner)} actions={actions} />
      {plaidReady(page.data) && (
        <div className="mt-4 max-w-2xl">
          <PlaidBanks />
        </div>
      )}
      {feedsConnected(page.data) && (
        <div className="mt-4 max-w-2xl">
          <FeedAccounts />
        </div>
      )}
      <div className="max-w-2xl">
        <AskSettingsCard api={api!} principal={String(principal ?? "")} />
      </div>
    </>
  );
}

export function IntegrationsScreen({ view, isOwner, actions }: { view: IntegrationsView; isOwner: boolean; actions: Actions }) {
  return (
    <section className="max-w-2xl">
      <h1 className="text-2xl font-semibold">Integrations</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">Keys are entered once and never shown again. Every change emails the owner.</p>
      <AlertAddress view={view} isOwner={isOwner} actions={actions} />
      <ul className="mt-6 space-y-4">
        {view.cards.map((c) => (
          <li key={c.service}>
            <ServiceCard card={c} view={view} actions={actions} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function useAction() {
  const [error, setError] = useState<string>();
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f() });
  const run = (f: () => Promise<unknown>) => {
    setError(undefined);
    m.mutate(f, { onError: (e) => setError(e instanceof Error ? e.message : String(e)) });
  };
  return { run, busy: m.isPending, error };
}

function AlertAddress({ view, isOwner, actions }: { view: IntegrationsView; isOwner: boolean; actions: Actions }) {
  const [address, setAddress] = useState(view.owner_alert_address ?? "");
  const { run, busy, error } = useAction();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    run(() => actions.setAlertAddress(address));
  };
  return (
    <div className="mt-6 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 className="font-medium">Owner alerts</h2>
      {isOwner ? (
        <form onSubmit={submit} className="mt-2 flex flex-wrap gap-2">
          <label className="sr-only" htmlFor="alert-address">
            Owner alert email
          </label>
          <input
            id="alert-address"
            type="email"
            required
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            placeholder="you@example.com"
            className="min-w-0 flex-1 rounded-md border border-slate-300 px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900"
          />
          <button type="submit" disabled={busy} className="rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white dark:bg-slate-100 dark:text-slate-900">
            Save address
          </button>
        </form>
      ) : (
        <p className="mt-1 text-sm">{view.owner_alert_address ? `Sent to ${view.owner_alert_address}` : "The owner hasn't set an alert address yet."}</p>
      )}
      <p className="mt-2 text-xs text-slate-500">Settings changes, new admins and new connections are emailed here right away.</p>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}

function ServiceCard({ card, view, actions }: { card: IntegrationCard; view: IntegrationsView; actions: Actions }) {
  const [secret, setSecret] = useState("");
  const [sender, setSender] = useState(card.sender ?? "");
  const [editing, setEditing] = useState(!card.connected);
  const { run, busy, error } = useAction();
  const save = (e: FormEvent) => {
    e.preventDefault();
    run(async () => {
      await actions.connect({ service: card.service, key: secret, sender: card.needs_sender ? sender : undefined });
      setSecret("");
      setEditing(false);
    });
  };
  const bad = card.status === IntegrationStatus.Error;
  return (
    <article className="rounded-lg border border-slate-200 p-4 dark:border-slate-800" aria-label={card.name}>
      <div className="flex items-start justify-between gap-2">
        <h2 className="font-medium">{card.name}</h2>
        <span
          className={`rounded-full px-2 py-0.5 text-xs ${
            !card.connected
              ? "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"
              : bad
                ? "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300"
                : "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
          }`}
        >
          {!card.connected ? "Off" : bad ? "Problem" : "On"}
        </span>
      </div>
      <p className="mt-1 text-sm" data-testid={`status-${card.service}`}>
        {statusText(card)}
      </p>
      {card.connected && card.sender && <p className="text-sm text-slate-500">Sends as {card.sender}</p>}
      {card.service === "resend" && card.connected && (view.emails_queued > 0n || view.emails_failed > 0n) && (
        <p className="text-sm text-slate-500">
          {view.emails_queued.toString()} waiting to send · {view.emails_failed.toString()} could not be sent
        </p>
      )}
      {editing ? (
        <form onSubmit={save} className="mt-3 space-y-2">
          {STEPS[card.service] && (
            <ol className="list-decimal space-y-1 pl-5 text-sm text-slate-600 dark:text-slate-400">
              {STEPS[card.service].map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ol>
          )}
          <label className="block text-sm">
            Key
            <input
              type="password"
              autoComplete="off"
              spellCheck={false}
              required
              value={secret}
              onChange={(e) => setSecret(e.target.value)}
              className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 font-mono dark:border-slate-700 dark:bg-slate-900"
            />
          </label>
          {card.needs_sender && (
            <label className="block text-sm">
              Sender
              <input
                required
                value={sender}
                onChange={(e) => setSender(e.target.value)}
                placeholder="Business OS <hello@yourdomain.com>"
                className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
          )}
          <div className="flex gap-2">
            <button type="submit" disabled={busy} className="rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white dark:bg-slate-100 dark:text-slate-900">
              Save
            </button>
            {card.connected && (
              <button type="button" onClick={() => setEditing(false)} className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">
                Cancel
              </button>
            )}
          </div>
        </form>
      ) : (
        <div className="mt-3 flex flex-wrap gap-2">
          <button
            type="button"
            disabled={busy || card.starts_at_ns !== undefined}
            onClick={() => run(() => actions.test(card.service))}
            className="rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900"
          >
            {busy ? "Working…" : "Test connection"}
          </button>
          <button type="button" onClick={() => setEditing(true)} className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">
            Replace key
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => run(() => actions.disconnect(card.service))}
            className="rounded-md border border-red-300 px-3 py-1.5 text-sm text-red-700 dark:border-red-900 dark:text-red-400"
          >
            Disconnect
          </button>
        </div>
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </article>
  );
}
