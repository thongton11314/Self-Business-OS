// Cash or split pay (#278; decision 0014, mockup board 21). The owner or HR
// sets how each person is paid; a change waits 24 hours and the person is told.
// After a payroll is posted, each cash part is a receipt the person signs on
// their phone, or the owner records a paper signature.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { CashReceiptStatus, PayMethod, type CashReceiptView, type PersonPayMethodView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { shortDate } from "./PayrollPage";
import { dateLocale, getLang, translate, useT, type MessageKey } from "../i18n";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const input = "rounded-md border border-slate-300 bg-white px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";

export function methodText(m: PayMethod, cash: bigint): string {
  const lang = getLang();
  if (m === PayMethod.Cash) return translate(lang, "cashpay.cash");
  if (m === PayMethod.Split) return translate(lang, "cashpay.split", { amount: dollars(cash) });
  return translate(lang, "cashpay.deposit");
}

const when = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

/** Cents typed as "200" or "150.50"; undefined when not a positive amount up to $10,000. */
export function cashCents(text: string): bigint | undefined {
  const t = text.trim();
  if (!/^\d{1,5}(\.\d{1,2})?$/.test(t)) return undefined;
  const c = BigInt(Math.round(Number(t) * 100));
  return c > 0n && c <= 1_000_000n ? c : undefined;
}

function MethodRow({ m, onSet, onCancel }: { m: PersonPayMethodView; onSet: (method: PayMethod, cash: bigint) => Promise<unknown>; onCancel: () => Promise<unknown> }) {
  const { t } = useT();
  const [editing, setEditing] = useState(false);
  const [method, setMethod] = useState<PayMethod>(m.method);
  const [cash, setCash] = useState(m.cash_cents > 0n ? (Number(m.cash_cents) / 100).toFixed(2) : "");
  const [error, setError] = useState<string>();
  const cents = method === PayMethod.Split ? cashCents(cash) : 0n;
  const save = useMutation({
    mutationFn: () => onSet(method, cents!),
    onSuccess: () => {
      setEditing(false);
      setError(undefined);
    },
    onError: (e) => setError(e.message),
  });
  const cancel = useMutation({ mutationFn: onCancel, onError: (e) => setError(e.message) });
  return (
    <li className="space-y-1 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="w-40 font-medium">{m.person_name}</span>
        <span>{methodText(m.method, m.cash_cents)}</span>
        {m.pending && (
          <span className="rounded bg-amber-100 px-1 text-xs text-amber-900">
            {t("cashpay.changesTo", { method: methodText(m.pending.method, m.pending.cash_cents).toLowerCase(), when: when(m.pending.effective_ns) })}
          </span>
        )}
        {!editing && (
          <button type="button" className={button} onClick={() => setEditing(true)} aria-label={t("cashpay.changeFor", { name: m.person_name })}>
            {t("cashpay.change")}
          </button>
        )}
        {m.pending && (
          <button type="button" className={button} disabled={cancel.isPending} onClick={() => cancel.mutate()} aria-label={t("cashpay.cancelFor", { name: m.person_name })}>
            {t("cashpay.cancel")}
          </button>
        )}
      </div>
      {editing && (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate();
          }}
        >
          <label className="flex flex-col">
            {t("cashpay.paidBy")}
            <select className={input} value={method} onChange={(e) => setMethod(e.target.value as PayMethod)}>
              <option value={PayMethod.Deposit}>{t("cashpay.deposit")}</option>
              <option value={PayMethod.Cash}>{t("cashpay.cash")}</option>
              <option value={PayMethod.Split}>{t("cashpay.splitOption")}</option>
            </select>
          </label>
          {method === PayMethod.Split && (
            <label className="flex flex-col">
              {t("cashpay.cashEach")}
              <input className={`${input} w-28`} inputMode="decimal" value={cash} onChange={(e) => setCash(e.target.value)} />
            </label>
          )}
          <button type="submit" className={button} disabled={cents === undefined || save.isPending}>
            {t("cashpay.save")}
          </button>
          <button type="button" className={button} onClick={() => setEditing(false)}>
            {t("cashpay.close")}
          </button>
        </form>
      )}
      {error && (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      )}
    </li>
  );
}

/** How each person is paid, for the owner and HR managers. */
export function PayMethodsScreen({
  methods,
  onSet,
  onCancel,
}: {
  methods: PersonPayMethodView[];
  onSet: (person: bigint, m: PayMethod, cash: bigint) => Promise<unknown>;
  onCancel: (person: bigint) => Promise<unknown>;
}) {
  const { t } = useT();
  return (
    <section aria-label={t("cashpay.title")} className="space-y-2">
      <h3 className="font-semibold">{t("cashpay.title")}</h3>
      {methods.length === 0 ? (
        <p className="text-sm text-slate-500">{t("cashpay.noOne")}</p>
      ) : (
        <ul className="space-y-2">
          {methods.map((m) => (
            <MethodRow key={m.person_id.toString()} m={m} onSet={(method, cash) => onSet(m.person_id, method, cash)} onCancel={() => onCancel(m.person_id)} />
          ))}
        </ul>
      )}
      <p className="text-xs text-slate-500">{t("cashpay.help")}</p>
    </section>
  );
}

export function PayMethods({ company }: { company: bigint }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["pay_methods", principal, company.toString()];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.pay_methods(company)) });
  const refresh = () => qc.invalidateQueries({ queryKey: key });
  if (q.error)
    return (
      <p role="alert" className="text-sm text-red-700">
        {q.error.message}
      </p>
    );
  if (!q.data) return null;
  return (
    <PayMethodsScreen
      methods={q.data}
      onSet={async (person_id, method, cash_cents) => {
        ok(await api!.set_pay_method({ company_id: company, person_id, method, cash_cents }));
        await refresh();
      }}
      onCancel={async (person) => {
        ok(await api!.cancel_pay_method(company, person));
        await refresh();
      }}
    />
  );
}

const STATUS_TEXT: Record<CashReceiptStatus, MessageKey> = {
  [CashReceiptStatus.Pending]: "cashpay.status.pending",
  [CashReceiptStatus.Signed]: "cashpay.status.signed",
  [CashReceiptStatus.Void]: "cashpay.status.void",
};

/** Receipts with an action per row: the person signs, or the owner records paper. */
export function CashReceiptList({
  receipts,
  showName,
  onSign,
  onPaper,
}: {
  receipts: CashReceiptView[];
  showName?: boolean;
  onSign?: (id: bigint) => Promise<unknown>;
  onPaper?: (id: bigint) => Promise<unknown>;
}) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: ({ id, paper }: { id: bigint; paper: boolean }) => (paper ? onPaper!(id) : onSign!(id)),
    onError: (e) => setError(e.message),
  });
  return (
    <div className="space-y-1">
      <ul className="space-y-1 text-sm">
        {receipts.map((r) => (
          <li key={r.id.toString()} className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{dollars(r.amount_cents)}</span>
            {showName && <span>{r.person_name}</span>}
            <span className="text-slate-500">
              {r.company_name}
              {r.location_name ? `, ${r.location_name}` : ""} · {t("cashpay.paid", { date: r.pay_date ? shortDate(r.pay_date) : "-" })}
            </span>
            <span className={r.status === CashReceiptStatus.Pending ? "text-amber-800" : "text-slate-500"}>
              {t(STATUS_TEXT[r.status])}
              {r.status === CashReceiptStatus.Signed && r.on_paper ? t("cashpay.onPaper") : ""}
              {r.status === CashReceiptStatus.Void && r.void_reason ? ` (${r.void_reason})` : ""}
            </span>
            {r.status === CashReceiptStatus.Pending && onSign && (
              <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate({ id: r.id, paper: false })}>
                {t("cashpay.received")}
              </button>
            )}
            {r.status === CashReceiptStatus.Pending && onPaper && (
              <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate({ id: r.id, paper: true })} aria-label={t("cashpay.paperFor", { name: r.person_name })}>
                {t("cashpay.paper")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

/** "Cash pay" in My pay: only when the person has receipts. */
export function MyCashReceipts() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["my_cash_receipts", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_cash_receipts()) });
  if (!q.data || q.data.length === 0) return null;
  return (
    <div className="space-y-1">
      <h3 className="font-semibold">{t("cashpay.mine")}</h3>
      <CashReceiptList
        receipts={q.data}
        onSign={async (id) => {
          ok(await api!.sign_cash_receipt(id));
          await qc.invalidateQueries({ queryKey: key });
        }}
      />
      <p className="text-xs text-slate-500">{t("cashpay.signHelp")}</p>
    </div>
  );
}

/** A posted period's cash receipts, for the owner and HR. */
export function PeriodCashReceipts({ company, start, canApprove }: { company: bigint; start: string; canApprove: boolean }) {
  const { t, tn } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["cash_receipts", principal, company.toString(), start];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.cash_receipts(company, start)) });
  if (!q.data || q.data.length === 0) return null;
  const waiting = q.data.filter((r) => r.status === CashReceiptStatus.Pending).length;
  return (
    <section aria-label={t("cashpay.receipts")} className="space-y-1">
      <h3 className="font-semibold">{t("cashpay.receipts")}</h3>
      <p className="text-sm">{waiting === 0 ? t("cashpay.allSigned") : tn("cashpay.waiting", waiting)}</p>
      <CashReceiptList
        receipts={q.data}
        showName
        onPaper={
          canApprove
            ? async (id) => {
                ok(await api!.sign_cash_receipt_on_paper(id));
                await qc.invalidateQueries({ queryKey: key });
              }
            : undefined
        }
      />
    </section>
  );
}
