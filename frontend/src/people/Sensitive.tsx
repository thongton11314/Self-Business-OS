// The private details section (#78): salary or pay rate, date of birth and home
// address, per company. HR (and the owner) open and change them; the person
// opens their own copy from Me; anyone else who sees the person sees only that
// the details exist. Opening is a logged view.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { NodeView, SealedView } from "../bindings/organization/organization";
import { hrIdentity, personIdentity } from "./keys";
import type { SensitiveFields, VaultApi } from "./vault";
import { getLang, translate, translateCount, useT } from "../i18n";

const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";

export type SensitiveApi = Pick<Api, "person_sensitive" | "save_person_sensitive" | "hr_key_version" | "sensitive_public_key" | "sensitive_key">;

/** The browser crypto, swappable in tests. */
export interface Vault {
  seal: (api: VaultApi, identity: Uint8Array, f: SensitiveFields) => Promise<Uint8Array>;
  key: (api: VaultApi, target: { company: bigint; version?: number } | "me") => Promise<{ vetKey: unknown; version: number }>;
  open: (vetKey: never, ct: Uint8Array) => SensitiveFields | Promise<SensitiveFields>;
}
// The vetKeys library loads only when private details are opened or saved.
export const realVault: Vault = {
  seal: async (api, id, f) => (await import("./vault")).seal(api, id, f),
  key: async (api, target) => (await import("./vault")).key(api, target),
  open: async (vetKey, ct) => (await import("./vault")).open(vetKey, ct),
};

export function payText(f: SensitiveFields): string {
  if (f.pay_cents === undefined) return "—";
  const amount = (f.pay_cents / 100).toLocaleString("en-US", { style: "currency", currency: "USD" });
  return translate(getLang(), f.pay_per === "year" ? "priv.perYear" : "priv.perHour", { amount });
}

/** Turns "25.50" into cents; undefined for blank or bad input. */
export function toCents(v: string): number | undefined {
  const t = v.replace(/[$,\s]/g, "");
  if (!/^\d+(\.\d{1,2})?$/.test(t)) return undefined;
  return Math.round(Number(t) * 100);
}

export function Sensitive({
  api,
  personId,
  companies,
  mine = false,
  canEdit = false,
  vault = realVault,
}: {
  api: SensitiveApi;
  personId: bigint;
  /** Companies the person works for. */
  companies: readonly NodeView[];
  mine?: boolean;
  canEdit?: boolean;
  vault?: Vault;
}) {
  const [show, setShow] = useState(false);
  const { t } = useT();
  return (
    <section aria-labelledby="private" className="space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 id="private" className="text-lg font-semibold">
        {t("priv.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{mine ? t("priv.mine") : t("priv.others")}</p>
      {show ? (
        <Details api={api} personId={personId} companies={companies} mine={mine} canEdit={canEdit} vault={vault} />
      ) : (
        <button type="button" className={button} onClick={() => setShow(true)}>
          {t("priv.show")}
        </button>
      )}
    </section>
  );
}

function Details({ api, personId, companies, mine, canEdit, vault }: { api: SensitiveApi; personId: bigint; companies: readonly NodeView[]; mine: boolean; canEdit: boolean; vault: Vault }) {
  const sealed = useQuery({ queryKey: ["person_sensitive", String(personId)], queryFn: async () => ok(await api.person_sensitive(personId)), retry: false });
  const { t } = useT();
  if (sealed.isLoading) return <p className="text-sm text-slate-500">{t("priv.loading")}</p>;
  if (sealed.isError) return <p className="text-sm text-slate-500">{t("priv.loadFailed", { error: sealed.error.message })}</p>;
  const rows = sealed.data ?? [];
  const list = mine ? rows.map((r) => r.company_id) : companies.map((c) => c.id);
  if (list.length === 0) return <p className="text-sm text-slate-500">{t("priv.nothing")}</p>;
  return (
    <ul className="space-y-3">
      {list.map((company) => (
        <li key={String(company)}>
          <CompanyDetails
            api={api}
            personId={personId}
            company={company}
            companyName={companies.find((c) => c.id === company)?.name ?? t("priv.company")}
            row={rows.find((r) => r.company_id === company)}
            mine={mine}
            canEdit={canEdit}
            vault={vault}
          />
        </li>
      ))}
    </ul>
  );
}

function CompanyDetails({
  api,
  personId,
  company,
  companyName,
  row,
  mine,
  canEdit,
  vault,
}: {
  api: SensitiveApi;
  personId: bigint;
  company: bigint;
  companyName: string;
  row?: SealedView;
  mine: boolean;
  canEdit: boolean;
  vault: Vault;
}) {
  const qc = useQueryClient();
  const opened = useQuery({
    queryKey: ["sensitive_open", String(personId), String(company), row?.updated_at_ns.toString() ?? "none", mine],
    enabled: !!row && (mine ? !!row.self_ciphertext : row.hr_can_open),
    queryFn: async () => {
      const r = row!;
      const { vetKey } = mine ? await vault.key(api, "me") : await vault.key(api, { company, version: r.hr_version });
      return await vault.open(vetKey as never, mine ? r.self_ciphertext! : r.hr_ciphertext);
    },
    retry: false,
  });
  const [editing, setEditing] = useState<{ pay: string; per: "hour" | "year"; dob: string; address: string }>();
  const save = useMutation({
    mutationFn: async (f: SensitiveFields) => {
      const version = ok(await api.hr_key_version(company));
      const [hr, own] = await Promise.all([vault.seal(api, hrIdentity(company, version), f), vault.seal(api, personIdentity(personId), f)]);
      ok(await api.save_person_sensitive({ person_id: personId, company_id: company, hr_version: version, hr_ciphertext: hr, self_ciphertext: own }));
    },
    onSuccess: () => {
      setEditing(undefined);
      void qc.invalidateQueries({ queryKey: ["person_sensitive", String(personId)] });
    },
  });
  const canOpen = !!row && (mine || row.hr_can_open);
  const { t } = useT();
  const f = opened.data;
  return (
    <div className="text-sm">
      <p className="font-medium">{companyName}</p>
      {!row && <p className="text-slate-500">{t("priv.nothing")}</p>}
      {row && !canOpen && <p className="text-slate-500">{t("priv.sealed")}</p>}
      {opened.isLoading && <p className="text-slate-500">{t("priv.opening")}</p>}
      {opened.isError && <p className="text-red-700">{t("priv.openFailed", { error: opened.error.message })}</p>}
      {f && !editing && (
        <dl className="mt-1 grid gap-2 sm:grid-cols-3">
          <div>
            <dt className="text-slate-500">{t("priv.pay")}</dt>
            <dd>{payText(f)}</dd>
          </div>
          <div>
            <dt className="text-slate-500">{t("priv.dob")}</dt>
            <dd>{f.date_of_birth ?? "—"}</dd>
          </div>
          <div>
            <dt className="text-slate-500">{t("priv.home")}</dt>
            <dd className="whitespace-pre-line">{f.home_address ?? "—"}</dd>
          </div>
        </dl>
      )}
      {canEdit && !mine && !editing && (!row || f) && (
        <button
          type="button"
          className={`${button} mt-2`}
          onClick={() =>
            setEditing({
              pay: f?.pay_cents !== undefined ? (f.pay_cents / 100).toFixed(2) : "",
              per: f?.pay_per ?? "hour",
              dob: f?.date_of_birth ?? "",
              address: f?.home_address ?? "",
            })
          }
        >
          {row ? t("priv.change") : t("priv.add")}
        </button>
      )}
      {editing && (
        <form
          aria-label={t("priv.formAt", { company: companyName })}
          className="mt-2 grid gap-2 sm:grid-cols-2"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate({
              pay_cents: toCents(editing.pay),
              pay_per: editing.per,
              date_of_birth: editing.dob || undefined,
              home_address: editing.address.trim() || undefined,
            });
          }}
        >
          <label>
            {t("priv.pay")}
            <span className="mt-1 flex gap-1">
              <input aria-label={t("priv.payAmount")} className={`${input} w-28`} inputMode="decimal" value={editing.pay} onChange={(e) => setEditing({ ...editing, pay: e.target.value })} />
              <select aria-label={t("priv.payPer")} className={input} value={editing.per} onChange={(e) => setEditing({ ...editing, per: e.target.value as "hour" | "year" })}>
                <option value="hour">{t("priv.optHour")}</option>
                <option value="year">{t("priv.optYear")}</option>
              </select>
            </span>
          </label>
          <label>
            {t("priv.dob")}
            <input type="date" className={`${input} mt-1 block`} value={editing.dob} onChange={(e) => setEditing({ ...editing, dob: e.target.value })} />
          </label>
          <label className="sm:col-span-2">
            {t("priv.home")}
            <textarea className={`${input} mt-1 block w-full`} rows={2} maxLength={300} value={editing.address} onChange={(e) => setEditing({ ...editing, address: e.target.value })} />
          </label>
          <div className="flex gap-2 sm:col-span-2">
            <button type="submit" className={button} disabled={save.isPending || (editing.pay.trim() !== "" && toCents(editing.pay) === undefined)}>
              {t("priv.save")}
            </button>
            <button type="button" className={button} onClick={() => setEditing(undefined)}>
              {t("priv.cancel")}
            </button>
          </div>
          {save.isError && <p className="text-red-700 sm:col-span-2">{save.error.message}</p>}
        </form>
      )}
    </div>
  );
}

export type RotateApi = Pick<Api, "rotate_hr_key" | "stale_sensitive" | "reseal_person_sensitive" | "sensitive_public_key" | "sensitive_key" | "hr_key_version">;

/** Re-seals every record at a company still on an older HR key; returns how many. */
export async function resealAll(api: RotateApi, company: bigint, vault: Vault = realVault): Promise<number> {
  const version = ok(await api.hr_key_version(company));
  let done = 0;
  for (;;) {
    const stale = ok(await api.stale_sensitive(company));
    if (stale.length === 0) return done;
    for (const r of stale) {
      const { vetKey } = await vault.key(api, { company, version: r.hr_version });
      const f = await vault.open(vetKey as never, r.hr_ciphertext);
      const ct = await vault.seal(api, hrIdentity(company, version), f);
      ok(await api.reseal_person_sensitive(r.person_id, company, version, ct));
      done++;
    }
  }
}

/** For HR: each company's key version, and a new key when someone with HR access leaves. */
export function HrKeys({ api, companies, vault = realVault }: { api: RotateApi; companies: readonly NodeView[]; vault?: Vault }) {
  return (
    <>
      {companies.map((c) => (
        <HrKey key={String(c.id)} api={api} company={c} vault={vault} />
      ))}
    </>
  );
}

function HrKey({ api, company, vault }: { api: RotateApi; company: NodeView; vault: Vault }) {
  const qc = useQueryClient();
  const version = useQuery({ queryKey: ["hr_key_version", String(company.id)], queryFn: async () => ok(await api.hr_key_version(company.id)), retry: false });
  const [note, setNote] = useState<string>();
  const rotate = useMutation({
    mutationFn: async () => {
      ok(await api.rotate_hr_key(company.id));
      return resealAll(api, company.id, vault);
    },
    onSuccess: (n) => setNote(translateCount(getLang(), "priv.rotated", n)),
    onSettled: () => void qc.invalidateQueries({ queryKey: ["hr_key_version", String(company.id)] }),
  });
  const { t } = useT();
  if (!version.data) return null;
  return (
    <section aria-label={t("priv.keyFor", { company: company.name })} className="flex flex-wrap items-center gap-3 rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
      <span>{t("priv.keyVersion", { company: company.name, version: version.data })}</span>
      <button type="button" className={button} disabled={rotate.isPending} onClick={() => rotate.mutate()}>
        {t("priv.newKey")}
      </button>
      <span className="text-xs text-slate-500">{t("priv.newKeyHelp")}</span>
      {rotate.isPending && <span className="text-slate-500">{t("priv.reencrypting")}</span>}
      {note && <span>{note}</span>}
      {rotate.isError && <span className="text-red-700">{rotate.error.message}</span>}
    </section>
  );
}
