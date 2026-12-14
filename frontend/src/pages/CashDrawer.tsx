// Cash drawers (#92; decision 0014 "Cash sales", mockup board 20). A manager
// sets up the location's drawer and float, records paid-outs with a receipt
// photo, and closes the day with a blind count: the expected amount is shown
// only after the count is in. Up to $10 off posts by itself; more needs a note
// and waits for the owner, who reviews it here. The canister decides who may do
// what.
import { useState } from "react";
import {
  CashCloseStatus,
  type CashCloseView,
  type CashDayView,
  type CashDrawerInput,
  type CashDrawerView,
  type CashPaidOutInput,
  type ClaimCategoryView,
  type NodeView,
} from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { centsOf } from "./BankMatch";
import { getLang, translate, useT } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-700 px-3 py-2 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-60";

/** Up to this far off posts by itself ($10). */
export const ALLOWANCE_CENTS = 1_000n;

export type CashActions = {
  day: (drawer: bigint) => Promise<CashDayView>;
  saveDrawer: (d: CashDrawerInput) => Promise<unknown>;
  categories: (unit: bigint) => Promise<ClaimCategoryView[]>;
  upload?: (f: File, unit: bigint) => Promise<bigint>;
  addPaidOut: (p: CashPaidOutInput) => Promise<unknown>;
  close: (drawer: bigint, day: string, counted: bigint, note: string) => Promise<CashCloseView>;
  review: (close: bigint, note: string) => Promise<unknown>;
  reopen: (close: bigint) => Promise<unknown>;
};

function signed(c: bigint): string {
  if (c === 0n) return "$0.00";
  return `${c < 0n ? "−" : "+"}${dollars(c < 0n ? -c : c)}`;
}

function offLabel(c: bigint): string {
  return translate(getLang(), c === 0n ? "cash.balanced" : c < 0n ? "cash.short" : "cash.over");
}

/** The Cash drawer tab: one location's drawer, and closes waiting for review. */
export function CashDrawers(p: {
  drawers: CashDrawerView[];
  /** Locations the caller may set a drawer up at. */
  units: NodeView[];
  toReview: CashCloseView[];
  actions: CashActions;
}) {
  const { t } = useT();
  const [picked, setPicked] = useState<bigint | undefined>(p.drawers[0]?.id);
  const drawer = p.drawers.find((d) => d.id === picked) ?? p.drawers[0];
  const free = p.units.filter((u) => !p.drawers.some((d) => d.unit_id === u.id));
  return (
    <div className="space-y-4">
      {p.toReview.length > 0 && <Reviews closes={p.toReview} actions={p.actions} />}
      {p.drawers.length > 1 && (
        <label className="text-sm">
          Drawer{" "}
          <select className={input} value={drawer?.id.toString()} onChange={(e) => setPicked(BigInt(e.target.value))}>
            {p.drawers.map((d) => (
              <option key={d.id.toString()} value={d.id.toString()}>
                {d.unit_name}: {d.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {drawer && <DrawerDay key={drawer.id.toString()} drawer={drawer} actions={p.actions} />}
      {free.length > 0 && <NewDrawer units={free} actions={p.actions} />}
      {!drawer && free.length === 0 && <p className="text-sm text-slate-500">{t("sales.noCashDrawerYou")}</p>}
    </div>
  );
}

function NewDrawer({ units, actions }: { units: NodeView[]; actions: CashActions }) {
  const { t } = useT();
  const [unit, setUnit] = useState(units[0]?.id.toString() ?? "");
  const [name, setName] = useState(() => translate(getLang(), "cash.defaultName"));
  const [float, setFloat] = useState("200");
  const [error, setError] = useState<string>();
  return (
    <form
      className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      aria-label={t("sales.setUpACash")}
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        const cents = float.trim() === "0" ? 0n : centsOf(float);
        if (cents === undefined) return setError(t("cash.err.float"));
        try {
          await actions.saveDrawer({ unit_id: BigInt(unit), name, float_cents: cents });
        } catch (err) {
          setError((err as Error).message);
        }
      }}
    >
      <p className="w-full text-sm font-medium">{t("sales.setUpACash")}</p>
      <label className="text-sm">
        Location{" "}
        <select className={input} value={unit} onChange={(e) => setUnit(e.target.value)}>
          {units.map((u) => (
            <option key={u.id.toString()} value={u.id.toString()}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Name <input className={input} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="text-sm">
        Float ($) <input className={`${input} w-24`} inputMode="decimal" value={float} onChange={(e) => setFloat(e.target.value)} />
      </label>
      <button type="submit" className={button}>
        {t("sales.addDrawer")}
      </button>
      {error && (
        <p role="alert" className="w-full text-sm text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

function DrawerDay({ drawer, actions }: { drawer: CashDrawerView; actions: CashActions }) {
  const [view, setView] = useState<CashDayView>();
  const [error, setError] = useState<string>();
  const [loading, setLoading] = useState(false);
  async function load() {
    setLoading(true);
    setError(undefined);
    try {
      setView(await actions.day(drawer.id));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
    }
  }
  if (!view && !loading && !error) void load();
  return (
    <div className="space-y-3">
      <h2 className="text-lg font-semibold">
        {drawer.unit_name}: {drawer.name}
        {view && <span className="ml-2 text-sm font-normal text-slate-500">{view.day}</span>}
      </h2>
      <p className="text-sm text-slate-500">Float {dollars(drawer.float_cents)}</p>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {view && <DayView view={view} actions={actions} reload={load} />}
    </div>
  );
}

export function DayView({ view, actions, reload }: { view: CashDayView; actions: CashActions; reload: () => Promise<void> }) {
  const { t } = useT();
  const close = view.close;
  return (
    <div className="space-y-3">
      <PaidOuts view={view} actions={actions} reload={reload} />
      {close ? (
        <Result close={close} actions={actions} reload={reload} />
      ) : view.can_close ? (
        <Count view={view} actions={actions} reload={reload} />
      ) : (
        <p className="text-sm text-slate-500">{t("sales.thisDayIsnT")}</p>
      )}
      <p className="text-xs text-slate-500">{t("sales.cashTipsGoTo")}</p>
    </div>
  );
}

function PaidOuts({ view, actions, reload }: { view: CashDayView; actions: CashActions; reload: () => Promise<void> }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const [amount, setAmount] = useState("");
  const [description, setDescription] = useState("");
  const [account, setAccount] = useState("");
  const [cats, setCats] = useState<ClaimCategoryView[]>();
  const [file, setFile] = useState<File>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const canAdd = view.can_close && actions.upload !== undefined;
  async function start() {
    setOpen(true);
    if (!cats) {
      try {
        const c = await actions.categories(view.drawer.unit_id);
        setCats(c);
        setAccount(c.find((x) => x.code === "6200")?.account_id.toString() ?? c[0]?.account_id.toString() ?? "");
      } catch (e) {
        setError((e as Error).message);
      }
    }
  }
  return (
    <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <p className="text-sm font-medium">{t("sales.paidOutOfThe")}</p>
      {view.paid_outs.length === 0 ? (
        <p className="text-sm text-slate-500">{t("sales.none2")}</p>
      ) : (
        <ul className="text-sm">
          {view.paid_outs.map((po) => (
            <li key={po.id.toString()} className="flex justify-between border-b border-slate-100 py-1 dark:border-slate-800">
              <span>{po.description} (receipt photo)</span>
              <span>−{dollars(po.amount_cents)}</span>
            </li>
          ))}
        </ul>
      )}
      {canAdd && !open && (
        <button type="button" className={`${button} mt-2`} onClick={start}>
          {t("sales.addAPaidOut")}
        </button>
      )}
      {open && (
        <form
          aria-label={t("sales.addAPaidOut")}
          className="mt-2 flex flex-wrap items-end gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            setError(undefined);
            const cents = centsOf(amount);
            if (cents === undefined) return setError(t("cash.err.amount"));
            if (!file) return setError(t("cash.err.photo"));
            if (!account) return setError(t("cash.err.account"));
            setBusy(true);
            try {
              const receipt = await actions.upload!(file, view.drawer.unit_id);
              await actions.addPaidOut({ drawer_id: view.drawer.id, amount_cents: cents, description, account_id: BigInt(account), receipt_file_id: receipt });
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
          <label className="text-sm">
            Amount ($) <input className={`${input} w-24`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label className="text-sm">
            What for <input className={input} value={description} onChange={(e) => setDescription(e.target.value)} />
          </label>
          <label className="text-sm">
            Account{" "}
            <select className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
              {(cats ?? []).map((c) => (
                <option key={c.account_id.toString()} value={c.account_id.toString()}>
                  {c.code} {c.name}
                </option>
              ))}
            </select>
          </label>
          <label className="text-sm">
            Receipt photo <input type="file" accept="image/*,application/pdf" capture="environment" onChange={(e) => setFile(e.target.files?.[0])} />
          </label>
          <button type="submit" className={button} disabled={busy}>
            {busy ? t("cash.saving") : t("cash.savePaidOut")}
          </button>
        </form>
      )}
      {error && (
        <p role="alert" className="mt-1 text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

function Count({ view, actions, reload }: { view: CashDayView; actions: CashActions; reload: () => Promise<void> }) {
  const { t } = useT();
  const [counted, setCounted] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  return (
    <form
      aria-label={t("sales.countTheCash")}
      className="space-y-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={async (e) => {
        e.preventDefault();
        setError(undefined);
        const cents = counted.trim() === "0" ? 0n : centsOf(counted);
        if (cents === undefined) return setError(t("cash.err.counted"));
        setBusy(true);
        try {
          await actions.close(view.drawer.id, view.day, cents, note);
          await reload();
        } catch (err) {
          setError((err as Error).message);
        } finally {
          setBusy(false);
        }
      }}
    >
      <p className="text-sm font-medium">{t("cash.step1")}</p>
      <p className="text-sm text-slate-600 dark:text-slate-300">{t("cash.countHelp", { float: dollars(view.drawer.float_cents) })}</p>
      <label className="block text-sm">
        Counted ($) <input className={`${input} w-32 text-lg`} inputMode="decimal" value={counted} onChange={(e) => setCounted(e.target.value)} />
      </label>
      <label className="block text-sm">
        Note (needed when more than $10 off) <input className={`${input} w-full`} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      <button type="submit" className={primary} disabled={busy}>
        {busy ? t("cash.submitting") : t("cash.submitCount")}
      </button>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

function Breakdown({ close }: { close: CashCloseView }) {
  const { t } = useT();
  const off = close.difference_cents;
  const big = (off < 0n ? -off : off) > ALLOWANCE_CENTS;
  const rows: [string, string][] = [
    [t("cash.row.float"), dollars(close.float_cents)],
    [t("cash.row.sales"), dollars(close.cash_sales_cents)],
    ...(close.cash_refunds_cents ? ([[t("cash.row.refunds"), `−${dollars(close.cash_refunds_cents)}`]] as [string, string][]) : []),
    ...(close.paid_out_cents ? ([[t("cash.row.paidOut"), `−${dollars(close.paid_out_cents)}`]] as [string, string][]) : []),
    [t("cash.row.expected"), dollars(close.expected_cents)],
    [t("cash.row.counted"), dollars(close.counted_cents)],
    [offLabel(off), signed(off)],
  ];
  return (
    <div>
      <table className="w-full text-sm" aria-label={t("sales.expectedAndCounted")}>
        <tbody>
          {rows.map(([k, v]) => (
            <tr key={k} className="border-b border-slate-100 dark:border-slate-800">
              <td className="py-1">{k}</td>
              <td className="text-right">{v}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className={`mt-2 rounded-md p-2 text-sm ${big ? "bg-amber-50 text-amber-900 dark:bg-amber-950 dark:text-amber-200" : "bg-teal-50 text-teal-900 dark:bg-teal-950 dark:text-teal-200"}`}>
        {close.status === CashCloseStatus.Review ? t("cash.result.review") : off === 0n ? t("cash.result.balanced") : big ? t("cash.result.reviewed") : t("cash.result.within")}
      </p>
      {close.note && <p className="mt-1 text-sm text-slate-600 dark:text-slate-300">{t("cash.note", { note: close.note })}</p>}
      {close.review_note && <p className="text-sm text-slate-600 dark:text-slate-300">{t("cash.ownerNote", { note: close.review_note })}</p>}
    </div>
  );
}

function Result({ close, actions, reload }: { close: CashCloseView; actions: CashActions; reload: () => Promise<void> }) {
  const { t } = useT();
  const bag = close.bag;
  return (
    <div className="space-y-3">
      <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
        <p className="text-sm font-medium">{t("cash.step2")}</p>
        <Breakdown close={close} />
      </div>
      <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
        <p className="text-sm font-medium">{t("cash.step3")}</p>
        {bag ? (
          <>
            <p className="text-sm">
              {t("cash.bag", { id: bag.id.toString() })} <strong>{dollars(bag.amount_cents)}</strong>
              {t("cash.bagLeaving", { float: dollars(close.float_cents) })}
            </p>
            <p className="text-sm text-slate-600 dark:text-slate-300">{bag.deposited ? t("cash.bagMatched") : t("cash.bagWaiting")}</p>
          </>
        ) : (
          <p className="text-sm text-slate-500">{t("sales.nothingOverTheFloat")}</p>
        )}
      </div>
      <ReopenButton close={close} actions={actions} reload={reload} />
    </div>
  );
}

function ReopenButton({ close, actions, reload }: { close: CashCloseView; actions: CashActions; reload: () => Promise<void> }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  if (close.bag?.deposited) return null;
  return (
    <div>
      <button
        type="button"
        className={button}
        onClick={async () => {
          setError(undefined);
          try {
            await actions.reopen(close.id);
            await reload();
          } catch (e) {
            setError((e as Error).message);
          }
        }}
      >
        {t("sales.reopenForARecount")}
      </button>
      <span className="ml-2 text-xs text-slate-500">{t("sales.theOwnerOrA")}</span>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

function Reviews({ closes, actions }: { closes: CashCloseView[]; actions: CashActions }) {
  const { t } = useT();
  return (
    <div className="space-y-2 rounded-lg border border-amber-300 p-3 dark:border-amber-800">
      <p className="text-sm font-medium">{t("sales.drawersToReview")}</p>
      {closes.map((c) => (
        <ReviewOne key={c.id.toString()} close={c} actions={actions} />
      ))}
    </div>
  );
}

function ReviewOne({ close, actions }: { close: CashCloseView; actions: CashActions }) {
  const { t } = useT();
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  return (
    <div className="border-t border-slate-100 pt-2 dark:border-slate-800">
      <p className="text-sm">
        {close.unit_name}, {close.day}: {offLabel(close.difference_cents).toLowerCase()} {dollars(close.difference_cents < 0n ? -close.difference_cents : close.difference_cents)}
      </p>
      <Breakdown close={close} />
      <div className="mt-2 flex flex-wrap gap-2">
        <input className={input} aria-label={t("sales.yourNote")} placeholder={t("sales.yourNote")} value={note} onChange={(e) => setNote(e.target.value)} />
        <button
          type="button"
          className={button}
          onClick={async () => {
            setError(undefined);
            try {
              await actions.review(close.id, note);
            } catch (e) {
              setError((e as Error).message);
            }
          }}
        >
          {t("sales.acceptAndPost")}
        </button>
        <button
          type="button"
          className={button}
          onClick={async () => {
            setError(undefined);
            try {
              await actions.reopen(close.id);
            } catch (e) {
              setError((e as Error).message);
            }
          }}
        >
          {t("sales.reopenForARecount")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}
