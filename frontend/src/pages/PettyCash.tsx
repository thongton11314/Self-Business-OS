// Petty cash per location (#145; design doc module 8). Accountants and the owner
// set up a location's fund, top it up from a bank account and count it; a count
// that differs posts to cash over and short. Managers record small cash
// purchases with a receipt photo, within their expense limit. The canister
// decides who may do what; this screen only hides what the caller can't use.
import { useState } from "react";
import {
  BankAccountKind,
  PettyCashEntryKind,
  type BankAccountView,
  type ClaimCategoryView,
  type NodeView,
  type PettyCashDetailView,
  type PettyCashFundView,
  type PettyCashPurchaseInput,
  type PettyCashTopUpInput,
} from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { centsOf } from "./BankMatch";
import { useT, type MessageKey, shortDate } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

export type PettyCashActions = {
  fund: (id: bigint) => Promise<PettyCashDetailView>;
  open: (unit: bigint, name: string) => Promise<unknown>;
  categories: (unit: bigint) => Promise<ClaimCategoryView[]>;
  bankAccounts: (unit: bigint) => Promise<BankAccountView[]>;
  upload?: (f: File, unit: bigint) => Promise<bigint>;
  purchase: (p: PettyCashPurchaseInput) => Promise<unknown>;
  topUp: (t: PettyCashTopUpInput) => Promise<unknown>;
  count: (fund: bigint, counted: bigint) => Promise<unknown>;
  review?: (entry: bigint) => Promise<unknown>;
};

const kindText: Record<PettyCashEntryKind, MessageKey> = {
  [PettyCashEntryKind.Purchase]: "petty.kind.purchase",
  [PettyCashEntryKind.TopUp]: "petty.kind.topUp",
  [PettyCashEntryKind.Count]: "petty.kind.count",
};

function signed(c: bigint): string {
  if (c === 0n) return "$0.00";
  return `${c < 0n ? "−" : "+"}${dollars(c < 0n ? -c : c)}`;
}

function Alert({ text }: { text?: string }) {
  return text ? (
    <p role="alert" className="w-full text-sm text-red-700">
      {text}
    </p>
  ) : null;
}

/** The Petty cash section: a location's fund, and setting one up. */
export function PettyCash(p: {
  funds: PettyCashFundView[];
  /** Locations the caller may set a fund up at (accountants and the owner). */
  units: NodeView[];
  actions: PettyCashActions;
}) {
  const [picked, setPicked] = useState<bigint | undefined>(p.funds[0]?.id);
  const fund = p.funds.find((f) => f.id === picked) ?? p.funds[0];
  const free = p.units.filter((u) => !p.funds.some((f) => f.unit_id === u.id));
  const { t } = useT();
  return (
    <div className="space-y-4">
      <h2 className="text-lg font-semibold">{t("petty.title")}</h2>
      {p.funds.length > 1 && (
        <label className="text-sm">
          {t("petty.location")}{" "}
          <select className={input} value={fund?.id.toString()} onChange={(e) => setPicked(BigInt(e.target.value))}>
            {p.funds.map((f) => (
              <option key={f.id.toString()} value={f.id.toString()}>
                {f.unit_name}: {f.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {fund && <Fund key={fund.id.toString()} fund={fund} actions={p.actions} />}
      {free.length > 0 && <NewFund units={free} actions={p.actions} />}
    </div>
  );
}

function NewFund({ units, actions }: { units: NodeView[]; actions: PettyCashActions }) {
  const [unit, setUnit] = useState(units[0]?.id.toString() ?? "");
  const { t } = useT();
  const [name, setName] = useState(() => t("petty.defaultName"));
  const [error, setError] = useState<string>();
  return (
    <form
      className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      aria-label={t("petty.setUpForm")}
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        try {
          await actions.open(BigInt(unit), name);
        } catch (err) {
          setError((err as Error).message);
        }
      }}
    >
      <p className="w-full text-sm font-medium">{t("petty.setUpHeading")}</p>
      <label className="text-sm">
        {t("petty.location")}{" "}
        <select className={input} value={unit} onChange={(e) => setUnit(e.target.value)}>
          {units.map((u) => (
            <option key={u.id.toString()} value={u.id.toString()}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("petty.name")} <input className={input} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <button type="submit" className={button}>
        {t("petty.setUp")}
      </button>
      <Alert text={error} />
    </form>
  );
}

export function Fund({ fund, actions }: { fund: PettyCashFundView; actions: PettyCashActions }) {
  const [view, setView] = useState<PettyCashDetailView>();
  const [error, setError] = useState<string>();
  const [loading, setLoading] = useState(false);
  const { t } = useT();
  async function load() {
    setLoading(true);
    setError(undefined);
    try {
      setView(await actions.fund(fund.id));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
    }
  }
  if (!view && !loading && !error) void load();
  return (
    <div className="space-y-3">
      <p className="text-sm">
        <span className="font-medium">
          {fund.unit_name}: {fund.name}
        </span>{" "}
        · {t("petty.balance")} <span className="font-semibold">{dollars(view?.fund.balance_cents ?? fund.balance_cents)}</span>
      </p>
      <Alert text={error} />
      {view && (
        <>
          {view.can_purchase && <Purchase view={view} actions={actions} reload={load} />}
          {view.can_manage && <TopUp view={view} actions={actions} reload={load} />}
          {view.can_manage && <Count view={view} actions={actions} reload={load} />}
          <Entries view={view} actions={actions} reload={load} />
        </>
      )}
    </div>
  );
}

function Entries({ view, actions, reload }: Part) {
  const [error, setError] = useState<string>();
  const { t } = useT();
  if (view.entries.length === 0) return <p className="text-sm text-slate-500">{t("petty.empty")}</p>;
  return (
    <>
      <table className="w-full text-sm">
        <thead>
          <tr className="text-left text-slate-500">
            <th className="py-1">{t("petty.date")}</th>
            <th>{t("petty.what")}</th>
            <th>{t("petty.details")}</th>
            <th className="text-right">{t("petty.change")}</th>
          </tr>
        </thead>
        <tbody>
          {view.entries.map((e) => (
            <tr key={e.id.toString()} className="border-t border-slate-100 dark:border-slate-800">
              <td className="whitespace-nowrap py-1">{shortDate(e.entry_date)}</td>
              <td>{t(kindText[e.kind])}</td>
              <td>
                {e.description}
                {e.receipt_file_id !== undefined && t("petty.receiptPhotoNote")}
              </td>
              <td className="text-right">
                {e.pending_cents === undefined ? (
                  signed(e.amount_cents)
                ) : (
                  <>
                    {t("petty.waitingReview", { amount: signed(e.pending_cents) })}
                    {view.can_review && actions.review && (
                      <button
                        type="button"
                        className={`${button} ml-2`}
                        onClick={async () => {
                          setError(undefined);
                          try {
                            await actions.review!(e.id);
                            await reload();
                          } catch (err) {
                            setError((err as Error).message);
                          }
                        }}
                      >
                        {t("petty.acceptCount")}
                      </button>
                    )}
                  </>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <Alert text={error} />
    </>
  );
}

type Part = { view: PettyCashDetailView; actions: PettyCashActions; reload: () => Promise<void> };

function Purchase({ view, actions, reload }: Part) {
  const unit = view.fund.unit_id;
  const [open, setOpen] = useState(false);
  const [amount, setAmount] = useState("");
  const [description, setDescription] = useState("");
  const [account, setAccount] = useState("");
  const [cats, setCats] = useState<ClaimCategoryView[]>();
  const [file, setFile] = useState<File>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  if (!actions.upload) return null;
  const limit = view.purchase_limit_cents;
  if (!open)
    return (
      <button
        type="button"
        className={button}
        onClick={async () => {
          setOpen(true);
          if (!cats) {
            try {
              const c = await actions.categories(unit);
              setCats(c);
              setAccount(c.find((x) => x.code === "6200")?.account_id.toString() ?? c[0]?.account_id.toString() ?? "");
            } catch (e) {
              setError((e as Error).message);
            }
          }
        }}
      >
        {t("petty.recordPurchase")}
      </button>
    );
  return (
    <form
      aria-label={t("petty.recordPurchase")}
      className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        const cents = centsOf(amount);
        if (cents === undefined) return setError(t("petty.enterAmount"));
        if (limit !== undefined && cents > limit) return setError(t("petty.overLimit", { limit: dollars(limit) }));
        if (!file) return setError(t("petty.takePhoto"));
        if (!account) return setError(t("petty.pickFor"));
        setBusy(true);
        try {
          const receipt = await actions.upload!(file, unit);
          await actions.purchase({ fund_id: view.fund.id, amount_cents: cents, description, account_id: BigInt(account), receipt_file_id: receipt });
          setOpen(false);
          setAmount("");
          setDescription("");
          setFile(undefined);
          await reload();
        } catch (err) {
          setError((err as Error).message);
        } finally {
          setBusy(false);
        }
      }}
    >
      <p className="w-full text-sm font-medium">
        {t("petty.recordPurchase")} {limit !== undefined && <span className="font-normal text-slate-500">{t("petty.upTo", { limit: dollars(limit) })}</span>}
      </p>
      <label className="text-sm">
        {t("petty.amount")} <input className={`${input} w-24`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
      </label>
      <label className="text-sm">
        {t("petty.whatFor")} <input className={input} value={description} onChange={(e) => setDescription(e.target.value)} />
      </label>
      <label className="text-sm">
        {t("petty.account")}{" "}
        <select className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
          {(cats ?? []).map((c) => (
            <option key={c.account_id.toString()} value={c.account_id.toString()}>
              {c.code} {c.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("petty.receiptPhoto")} <input type="file" accept="image/*,application/pdf" capture="environment" onChange={(e) => setFile(e.target.files?.[0])} />
      </label>
      <button type="submit" className={button} disabled={busy}>
        {busy ? t("petty.saving") : t("petty.savePurchase")}
      </button>
      <Alert text={error} />
    </form>
  );
}

function TopUp({ view, actions, reload }: Part) {
  const [banks, setBanks] = useState<BankAccountView[]>();
  const [bank, setBank] = useState("");
  const [amount, setAmount] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  if (!banks)
    return (
      <button
        type="button"
        className={button}
        onClick={async () => {
          try {
            const b = (await actions.bankAccounts(view.fund.unit_id)).filter((x) => !x.archived && x.kind !== BankAccountKind.CreditCard);
            setBanks(b);
            setBank(b[0]?.id.toString() ?? "");
          } catch (e) {
            setError((e as Error).message);
          }
        }}
      >
        {t("petty.topUp")}
      </button>
    );
  return (
    <form
      aria-label={t("petty.topUpForm")}
      className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        const cents = centsOf(amount);
        if (cents === undefined) return setError(t("petty.enterAmount"));
        if (!bank) return setError(t("petty.pickBank"));
        setBusy(true);
        try {
          await actions.topUp({ fund_id: view.fund.id, amount_cents: cents, bank_account_id: BigInt(bank) });
          setAmount("");
          setBanks(undefined);
          await reload();
        } catch (err) {
          setError((err as Error).message);
        } finally {
          setBusy(false);
        }
      }}
    >
      <p className="w-full text-sm font-medium">{t("petty.topUpHeading")}</p>
      {banks.length === 0 ? (
        <p className="text-sm text-slate-500">{t("petty.noBank")}</p>
      ) : (
        <>
          <label className="text-sm">
            {t("petty.from")}{" "}
            <select className={input} value={bank} onChange={(e) => setBank(e.target.value)}>
              {banks.map((b) => (
                <option key={b.id.toString()} value={b.id.toString()}>
                  {b.name}
                  {b.last4 && ` ····${b.last4}`}
                </option>
              ))}
            </select>
          </label>
          <label className="text-sm">
            {t("petty.amount")} <input className={`${input} w-24`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <button type="submit" className={button} disabled={busy}>
            {busy ? t("petty.saving") : t("petty.saveTopUp")}
          </button>
        </>
      )}
      <Alert text={error} />
    </form>
  );
}

function Count({ view, actions, reload }: Part) {
  const [counted, setCounted] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  return (
    <form
      aria-label={t("petty.countForm")}
      className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        const cents = counted.trim() === "0" ? 0n : centsOf(counted);
        if (cents === undefined) return setError(t("petty.enterCounted"));
        setBusy(true);
        try {
          await actions.count(view.fund.id, cents);
          setCounted("");
          await reload();
        } catch (err) {
          setError((err as Error).message);
        } finally {
          setBusy(false);
        }
      }}
    >
      <p className="w-full text-sm font-medium">{t("petty.countHeading")}</p>
      <label className="text-sm">
        {t("petty.counted")} <input className={`${input} w-24`} inputMode="decimal" value={counted} onChange={(e) => setCounted(e.target.value)} />
      </label>
      <button type="submit" className={button} disabled={busy}>
        {busy ? t("petty.saving") : t("petty.saveCount")}
      </button>
      <p className="w-full text-xs text-slate-500">{t("petty.overShort")}</p>
      <Alert text={error} />
    </form>
  );
}
