// Settings › Connections (#70, 0102): a card per outside service. Keys are pasted once and
// never shown again: the canister returns only the last four characters.
import { PointOfSaleSettings } from "./SalesPage";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { IntegrationStatus, type ConnectIntegration, type IntegrationCard, type IntegrationsView } from "../bindings/organization/organization";
import { useRoles } from "../shell/Shell";
import { hasOwnerPowers } from "../nav/roles";
import { AskSettingsCard } from "../assistant/AskSettings";
import { OutsideAssistantCard } from "../assistant/OutsideAssistant";
import { FeedAccounts } from "./FeedAccounts";
import { PlaidBanks } from "./PlaidBanks";
import { getLang, translate, useT, type MessageKey } from "../i18n";

/** Plain status line for a card. */
export function statusText(card: IntegrationCard, nowMs = Date.now()): string {
  const lang = getLang();
  if (!card.connected) return translate(lang, "integ.notConnected");
  const key = card.key_last4 ? translate(lang, "integ.keyEnding", { last4: card.key_last4 }) : "";
  if (card.starts_at_ns !== undefined) {
    const at = new Date(Number(card.starts_at_ns / 1_000_000n));
    const hours = Math.max(1, Math.round((at.getTime() - nowMs) / 3_600_000));
    return translate(lang, "integ.startsIn", { key, hours });
  }
  switch (card.status) {
    case IntegrationStatus.Ok:
      return translate(lang, "integ.working", { key });
    case IntegrationStatus.Error:
      return translate(lang, "integ.problem", { key, detail: card.status_detail ?? translate(lang, "integ.lastTestFailed") });
    default:
      return translate(lang, "integ.notTested", { key });
  }
}

const STEPS: Record<string, MessageKey[]> = {
  resend: ["integ.steps.resend.1", "integ.steps.resend.2", "integ.steps.resend.3", "integ.steps.resend.4"],
  square: ["integ.steps.square.1", "integ.steps.square.2", "integ.steps.square.3", "integ.steps.square.4"],
  "google-maps": ["integ.steps.googleMaps.1", "integ.steps.googleMaps.2", "integ.steps.googleMaps.3", "integ.steps.googleMaps.4"],
  "square-sandbox": ["integ.steps.squareSandbox.1", "integ.steps.squareSandbox.2", "integ.steps.squareSandbox.3"],
  simplefin: ["integ.steps.simplefin.1", "integ.steps.simplefin.2", "integ.steps.simplefin.3", "integ.steps.simplefin.4"],
  plaid: ["integ.steps.plaid.1", "integ.steps.plaid.2", "integ.steps.plaid.3", "integ.steps.plaid.4"],
  "plaid-sandbox": ["integ.steps.plaidSandbox.1", "integ.steps.plaidSandbox.2", "integ.steps.plaidSandbox.3"],
  anthropic: ["integ.steps.anthropic.1", "integ.steps.anthropic.2", "integ.steps.anthropic.3", "integ.steps.anthropic.4"],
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
  test: (service: string) => Promise<IntegrationCard>;
  disconnect: (service: string) => Promise<unknown>;
  setAlertAddress: (address: string) => Promise<unknown>;
};

export function IntegrationsPage() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["integrations", principal];
  const { t } = useT();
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
      const card = ok(await api!.test_integration(s));
      await done();
      return card;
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
  if (page.isPending) return <p>{t("integ.loading")}</p>;
  if (page.isError) {
    return (
      <section>
        <h1 className="text-2xl font-semibold">{t("integ.title")}</h1>
        <p role="alert" className="mt-2 text-red-700 dark:text-red-400">
          {page.error.message}
        </p>
      </section>
    );
  }
  return (
    <>
      <IntegrationsScreen view={page.data} actions={actions} />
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
      <PointOfSaleSettings />
    </>
  );
}

export function IntegrationsScreen({ view, actions }: { view: IntegrationsView; isOwner?: boolean; actions: Actions }) {
  const { t } = useT();
  return (
    <section className="max-w-2xl">
      <h1 className="text-2xl font-semibold">{t("integ.title")}</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">{t("integ.help")}</p>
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

/** Settings › Alerts and emails (0102): the owner alert address, moved from Connections. */
export function OwnerAlerts() {
  const { api, principal } = useAuth();
  const roles = useRoles();
  const qc = useQueryClient();
  const key = ["integrations", principal];
  const page = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.list_integrations()) });
  if (!page.data)
    return page.isError ? (
      <p role="alert" className="text-sm text-red-700 dark:text-red-400">
        {page.error.message}
      </p>
    ) : null;
  const actions = {
    setAlertAddress: async (a: string) => {
      ok(await api!.set_owner_alert_address(a));
      await qc.invalidateQueries({ queryKey: key });
    },
  };
  return <AlertAddress view={page.data} isOwner={hasOwnerPowers(roles)} actions={actions} />;
}

/** Settings › Ask assistant (0102): the model, spend limit and outside assistants, moved from Connections. */
export function AskSettingsPage() {
  const { api, principal } = useAuth();
  const { t } = useT();
  return (
    <section className="max-w-2xl">
      <h1 className="text-2xl font-semibold">{t("menu.sub.askSettings")}</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">{t("settings.job.askSettings")}</p>
      {api && (
        <>
          <AskSettingsCard api={api} principal={String(principal ?? "")} />
          <OutsideAssistantCard api={api} principal={String(principal ?? "")} />
        </>
      )}
    </section>
  );
}

export function AlertAddress({ view, isOwner, actions }: { view: IntegrationsView; isOwner: boolean; actions: Pick<Actions, "setAlertAddress"> }) {
  const [address, setAddress] = useState(view.owner_alert_address ?? "");
  const { t } = useT();
  const { run, busy, error } = useAction();
  const [saved, setSaved] = useState<string>();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setSaved(undefined);
    run(async () => {
      await actions.setAlertAddress(address);
      setSaved(address.trim());
    });
  };
  return (
    <div className="mt-6 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 className="font-medium">{t("integ.ownerAlerts")}</h2>
      {isOwner ? (
        <form onSubmit={submit} className="mt-2 flex flex-wrap gap-2">
          <label className="sr-only" htmlFor="alert-address">
            {t("integ.alertEmail")}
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
          <button type="submit" disabled={busy} aria-busy={busy} className="rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900">
            {busy ? t("integ.saving") : t("integ.saveAddress")}
          </button>
        </form>
      ) : (
        <p className="mt-1 text-sm">{view.owner_alert_address ? t("integ.sentTo", { address: view.owner_alert_address }) : t("integ.noAddress")}</p>
      )}
      <p className="mt-2 text-xs text-slate-500">{t("integ.alertHelp")}</p>
      {saved && !error && (
        <p role="status" data-testid="alert-saved" className="mt-2 text-sm text-emerald-700 dark:text-emerald-400">
          {t("integ.alertSaved", { address: saved })}
        </p>
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}

/** Resend's free test sender: no domain needed, reaches only the account's own address. */
export const TEST_SENDER = "Business OS <onboarding@resend.dev>";

/** True while email goes out from Resend's test sender. */
export function usesTestSender(sender?: string): boolean {
  return !!sender && /@resend\.dev>?\s*$/i.test(sender.trim());
}

/** The steps to send from the business's own domain (0047). */
function CompanyDomain() {
  const { t } = useT();
  return (
    <details className="mt-2 text-sm">
      <summary className="cursor-pointer font-medium text-teal-700 dark:text-teal-400">{t("integ.domain.title")}</summary>
      <ol className="mt-2 list-decimal space-y-1 pl-5 text-slate-600 dark:text-slate-400">
        {(["integ.domain.1", "integ.domain.2", "integ.domain.3", "integ.domain.4", "integ.domain.5"] as const).map((k) => (
          <li key={k}>{t(k)}</li>
        ))}
      </ol>
    </details>
  );
}

function ServiceCard({ card, view, actions }: { card: IntegrationCard; view: IntegrationsView; actions: Actions }) {
  const [secret, setSecret] = useState("");
  // Email starts with Resend's free test sender; a company domain comes later (0047).
  const [sender, setSender] = useState(card.sender ?? (card.service === "resend" ? TEST_SENDER : ""));
  const [editing, setEditing] = useState(!card.connected);
  const { t } = useT();
  const { run, busy, error } = useAction();
  // The last test's answer, shown by the button so a press always gives feedback.
  const [tested, setTested] = useState<{ ok: boolean; detail: string }>();
  const [testing, setTesting] = useState(false);
  const test = () => {
    setTested(undefined);
    setTesting(true);
    run(async () => {
      try {
        const res = await actions.test(card.service);
        const good = res.status === IntegrationStatus.Ok;
        setTested({ ok: good, detail: res.status_detail ?? "" });
      } catch (e) {
        setTested({ ok: false, detail: e instanceof Error ? e.message : String(e) });
      } finally {
        setTesting(false);
      }
    });
  };
  const save = (e: FormEvent) => {
    e.preventDefault();
    setTested(undefined);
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
          {!card.connected ? t("integ.off") : bad ? t("integ.badge.problem") : t("integ.on")}
        </span>
      </div>
      <p className="mt-1 text-sm" data-testid={`status-${card.service}`}>
        {statusText(card)}
      </p>
      {card.connected && card.sender && <p className="text-sm text-slate-500">{t("integ.sendsAs", { sender: card.sender })}</p>}
      {card.service === "resend" && card.connected && usesTestSender(card.sender) && <p className="text-sm text-amber-800 dark:text-amber-300">{t("integ.testSender")}</p>}
      {card.service === "resend" && card.connected && !editing && <CompanyDomain />}
      {card.service === "resend" && card.connected && (view.emails_queued > 0n || view.emails_failed > 0n) && (
        <p className="text-sm text-slate-500">{t("integ.emailQueue", { queued: view.emails_queued.toString(), failed: view.emails_failed.toString() })}</p>
      )}
      {editing ? (
        <form onSubmit={save} className="mt-3 space-y-2">
          {STEPS[card.service] && (
            <ol className="list-decimal space-y-1 pl-5 text-sm text-slate-600 dark:text-slate-400">
              {STEPS[card.service].map((s) => (
                <li key={s}>{t(s)}</li>
              ))}
            </ol>
          )}
          <label className="block text-sm">
            {t("integ.key")}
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
          {card.service === "resend" && <CompanyDomain />}
          {card.needs_sender && (
            <label className="block text-sm">
              {t("integ.sender")}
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
              {t("integ.save")}
            </button>
            {card.connected && (
              <button type="button" onClick={() => setEditing(false)} className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">
                {t("integ.cancel")}
              </button>
            )}
          </div>
        </form>
      ) : (
        <div className="mt-3 flex flex-wrap gap-2">
          <button
            type="button"
            disabled={busy || card.starts_at_ns !== undefined}
            onClick={test}
            aria-busy={testing}
            className="inline-flex items-center gap-2 rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900"
          >
            {testing && <span aria-hidden="true" className="h-3 w-3 animate-spin rounded-full border-2 border-current border-t-transparent" />}
            {testing ? t("integ.testing") : busy ? t("integ.working2") : t("integ.test")}
          </button>
          <button type="button" onClick={() => setEditing(true)} className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">
            {t("integ.replace")}
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => run(() => actions.disconnect(card.service))}
            className="rounded-md border border-red-300 px-3 py-1.5 text-sm text-red-700 dark:border-red-900 dark:text-red-400"
          >
            {t("integ.disconnect")}
          </button>
        </div>
      )}
      {tested && (
        <p
          role={tested.ok ? "status" : "alert"}
          data-testid={`test-result-${card.service}`}
          className={`mt-2 text-sm ${tested.ok ? "text-emerald-700 dark:text-emerald-400" : "text-red-700 dark:text-red-400"}`}
        >
          {tested.ok ? t("integ.testOk", { detail: tested.detail }) : t("integ.testFailed", { detail: tested.detail || t("integ.lastTestFailed") })}
        </p>
      )}
      {error && !tested && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </article>
  );
}
