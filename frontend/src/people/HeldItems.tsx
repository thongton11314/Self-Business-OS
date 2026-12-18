// Keys, company cards, equipment, cash drawers and uniforms each person holds
// (#586, board 93): a place's list with who holds each item, the items on a
// person's page, the hand-back actions the leaving page reuses, and the
// person's own items on Me.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HandBack, HeldItemKind, HoldingStatus, NodeKindKey } from "../bindings/organization/enums";
import { type HeldItemView, type HoldingView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { shortDate, useT, type MessageKey } from "../i18n";
import { Button, FIELD } from "../ui/controls";
import { RowActions } from "../ui/RowActions";
import { StatusChip, type Tone } from "../ui/StatusChip";
import { useNodes } from "../shell/data";
import { useStartPlace } from "../shell/company";

export type HoldApi = Pick<Api, "held_items" | "save_held_item" | "give_held_item" | "close_holding" | "person_holdings">;
type CloseApi = Pick<Api, "close_holding">;

export const HOLD_KEY = ["holdings"];
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";

export const KIND_WORD: Record<HeldItemKind, MessageKey> = {
  [HeldItemKind.Key]: "hold.kind.key",
  [HeldItemKind.Card]: "hold.kind.card",
  [HeldItemKind.Equipment]: "hold.kind.equipment",
  [HeldItemKind.CashDrawer]: "hold.kind.cashDrawer",
  [HeldItemKind.Uniform]: "hold.kind.uniform",
  [HeldItemKind.Other]: "hold.kind.other",
};

const STATUS_WORD: Record<HoldingStatus, { key: MessageKey; tone: Tone }> = {
  [HoldingStatus.Held]: { key: "hold.status.held", tone: "neutral" },
  [HoldingStatus.Returned]: { key: "hold.status.returned", tone: "good" },
  [HoldingStatus.NotReturned]: { key: "hold.status.notReturned", tone: "bad" },
  [HoldingStatus.WrittenOff]: { key: "hold.status.writtenOff", tone: "bad" },
};

/** "Supplies card ••4821": a card shows only its last 4 digits. */
export function itemName(x: { label: string; card_last4?: string }): string {
  return x.card_last4 ? `${x.label} ••${x.card_last4}` : x.label;
}

/** Returned, Not returned or Write off for one held item; the last two ask what happened. */
export function HandBackActions({ api, holdingId, label, onDone }: { api: CloseApi; holdingId: bigint; label: string; onDone?: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [mode, setMode] = useState<"not_returned" | "write_off">();
  const [note, setNote] = useState("");
  const close = useMutation({
    mutationFn: async ({ how, note }: { how: HandBack; note?: string }) => ok(await api.close_holding(holdingId, how, note ?? null)),
    onSuccess: () => {
      setMode(undefined);
      onDone?.();
    },
    onSettled: () => qc.invalidateQueries({ queryKey: HOLD_KEY }),
  });
  return (
    <div className="flex flex-col items-end gap-2">
      <RowActions label={t("hold.actions", { item: label })}>
        <Button disabled={close.isPending} onClick={() => close.mutate({ how: HandBack.Returned })}>
          {t("hold.returned")}
        </Button>
        <Button disabled={close.isPending} onClick={() => setMode("not_returned")}>
          {t("hold.notReturned")}
        </Button>
        <Button disabled={close.isPending} onClick={() => setMode("write_off")}>
          {t("hold.writeOff")}
        </Button>
      </RowActions>
      {mode && (
        <form
          aria-label={t(mode === "write_off" ? "hold.writeOffTitle" : "hold.notReturnedTitle", { item: label })}
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            close.mutate({ how: mode === "write_off" ? HandBack.WriteOff : HandBack.NotReturned, note: note.trim() });
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.what")}</span>
            <input className={FIELD} required maxLength={300} value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <Button type="submit" variant="primary" disabled={close.isPending || !note.trim()}>
            {t(mode === "write_off" ? "hold.writeOff" : "hold.notReturned")}
          </Button>
          <Button onClick={() => setMode(undefined)}>{t("hold.cancel")}</Button>
        </form>
      )}
      {close.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {close.error.message}
        </p>
      )}
    </div>
  );
}

function HoldingLine({ h, api, showPerson }: { h: HoldingView; api?: CloseApi; showPerson?: boolean }) {
  const { t } = useT();
  const word = STATUS_WORD[h.status];
  const bits = [t(KIND_WORD[h.kind]), h.place, t("hold.givenOn", { date: shortDate(h.given_on) })];
  if (showPerson) bits.unshift(h.person);
  if (h.status === HoldingStatus.Held) bits.push(t(h.confirmed_at_ns !== undefined ? "hold.confirmed" : "hold.notConfirmed"));
  if (h.note) bits.push(h.note);
  return (
    <li className="flex items-start justify-between gap-3 py-2">
      <div className="min-w-0">
        <p className="font-medium">{itemName(h)}</p>
        <p className="text-xs text-slate-600 dark:text-slate-400">{bits.join(" · ")}</p>
      </div>
      <div className="flex shrink-0 items-start gap-2">
        <StatusChip tone={word.tone}>{t(word.key)}</StatusChip>
        {api && h.status === HoldingStatus.Held && <HandBackActions api={api} holdingId={h.id} label={h.label} />}
      </div>
    </li>
  );
}

/** Hand an unassigned item at one of the person's places to them. */
function GiveForm({ api, person, places }: { api: HoldApi; person: bigint; places: bigint[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const free = useQuery({
    queryKey: [...HOLD_KEY, "free", places.map(String).join(",")],
    queryFn: async () => (await Promise.all(places.map(async (p) => ok(await api.held_items(p, false))))).flat().filter((i) => !i.holding),
    retry: false,
  });
  const [item, setItem] = useState("");
  const give = useMutation({
    mutationFn: async () => ok(await api.give_held_item(BigInt(item), person)),
    onSuccess: () => setItem(""),
    onSettled: () => qc.invalidateQueries({ queryKey: HOLD_KEY }),
  });
  const options = free.data ?? [];
  return (
    <form
      aria-label={t("hold.give")}
      className="mt-2 flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        give.mutate();
      }}
    >
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.item")}</span>
        <select className={FIELD} value={item} onChange={(e) => setItem(e.target.value)} required>
          <option value="">{options.length ? t("hold.pick") : t("hold.noneFree")}</option>
          {options.map((i) => (
            <option key={String(i.id)} value={String(i.id)}>
              {itemName(i)} ({t(KIND_WORD[i.kind])})
            </option>
          ))}
        </select>
      </label>
      <Button type="submit" variant="primary" disabled={!item || give.isPending}>
        {t("hold.give")}
      </Button>
      {give.error && (
        <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
          {give.error.message}
        </p>
      )}
    </form>
  );
}

/** The items on a person's page: what they hold and held, and Hand out an item. */
export function PersonHoldsScreen({ api, person, canManage }: { api: HoldApi; person: Pick<PersonView, "id" | "jobs">; canManage: boolean }) {
  const { t } = useT();
  const list = useQuery({ queryKey: [...HOLD_KEY, "person", String(person.id)], queryFn: async () => ok(await api.person_holdings(person.id)), retry: false });
  if (!list.data) return null;
  const places = [...new Set(person.jobs.filter((j) => j.current).map((j) => j.location_id ?? j.company_id))];
  return (
    <section aria-labelledby="holds" className="space-y-1">
      <h3 id="holds" className="font-medium">
        {t("hold.personTitle")}
      </h3>
      {list.data.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("hold.personNone")}</p>
      ) : (
        <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
          {list.data.map((h) => (
            <HoldingLine key={String(h.id)} h={h} api={canManage ? api : undefined} />
          ))}
        </ul>
      )}
      {canManage && places.length > 0 && <GiveForm api={api} person={person.id} places={places} />}
    </section>
  );
}

export function PersonHolds({ person }: { person: PersonView }) {
  const { api } = useAuth();
  if (!api) return null;
  return <PersonHoldsScreen api={api} person={person} canManage={person.can_manage} />;
}

const blank = { kind: HeldItemKind.Key, label: "", value: "", serial: "", last4: "" };

function AddItem({ api, place, onDone }: { api: HoldApi; place: bigint; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [f, setF] = useState(blank);
  const save = useMutation({
    mutationFn: async () => {
      const dollars = f.value.replace(/[$,\s]/g, "");
      const value = dollars ? BigInt(Math.round(Number(dollars) * 100)) : undefined;
      return ok(
        await api.save_held_item({
          id: undefined,
          place_id: place,
          kind: f.kind,
          label: f.label.trim(),
          value_cents: value,
          serial: f.serial.trim() || undefined,
          card_last4: f.kind === HeldItemKind.Card && f.last4.trim() ? f.last4.trim() : undefined,
        }),
      );
    },
    onSuccess: () => {
      setF(blank);
      onDone();
    },
    onSettled: () => qc.invalidateQueries({ queryKey: HOLD_KEY }),
  });
  return (
    <form
      aria-label={t("hold.add")}
      className={`${card} flex flex-wrap items-end gap-2`}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.kind")}</span>
        <select className={FIELD} value={f.kind} onChange={(e) => setF({ ...f, kind: e.target.value as HeldItemKind })}>
          {Object.values(HeldItemKind).map((k) => (
            <option key={k} value={k}>
              {t(KIND_WORD[k])}
            </option>
          ))}
        </select>
      </label>
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.name")}</span>
        <input className={FIELD} required maxLength={80} value={f.label} onChange={(e) => setF({ ...f, label: e.target.value })} />
      </label>
      {f.kind === HeldItemKind.Card && (
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.last4")}</span>
          <input className={FIELD} inputMode="numeric" pattern="[0-9]{4}" maxLength={4} value={f.last4} onChange={(e) => setF({ ...f, last4: e.target.value })} />
        </label>
      )}
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.serial")}</span>
        <input className={FIELD} maxLength={60} value={f.serial} onChange={(e) => setF({ ...f, serial: e.target.value })} />
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.value")}</span>
        <input className={FIELD} inputMode="decimal" value={f.value} onChange={(e) => setF({ ...f, value: e.target.value })} />
      </label>
      <Button type="submit" variant="primary" disabled={!f.label.trim() || save.isPending}>
        {t("hold.addSave")}
      </Button>
      <p className="w-full text-xs text-slate-500">{t("hold.last4Help")}</p>
      {save.error && (
        <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
          {save.error.message}
        </p>
      )}
    </form>
  );
}

/** Who holds an item, or that nobody does. */
export function holderText(i: HeldItemView, t: ReturnType<typeof useT>["t"]): string {
  if (i.holding) return t("hold.heldBy", { name: i.holding.person, date: shortDate(i.holding.given_on) });
  if (i.last_status === HoldingStatus.NotReturned && i.last_holder) return t("hold.keptBy", { name: i.last_holder });
  if (i.archived) return t("hold.status.writtenOff");
  return t("hold.unassigned");
}

/** A place's keys, cards and equipment and who holds each (People › Keys and equipment). */
export function HeldItemsScreen({ api, places, start }: { api: HoldApi; places: readonly NodeView[]; /** The top bar's place or company (#743). */ start?: bigint }) {
  const { t } = useT();
  const [picked, setPlace] = useState<string>();
  const place = picked ?? (places.some((p) => p.id === start) ? String(start) : places[0] ? String(places[0].id) : "");
  const [adding, setAdding] = useState(false);
  const [gone, setGone] = useState(false);
  const items = useQuery({
    queryKey: [...HOLD_KEY, "place", place, gone],
    enabled: !!place,
    queryFn: async () => ok(await api.held_items(BigInt(place), gone)),
    retry: false,
  });
  const rows = items.data ?? [];
  const held = rows.filter((i) => i.holding).length;
  return (
    <div className="space-y-4">
      <h1 className="text-2xl font-semibold">{t("hold.title")}</h1>
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("hold.place")}</span>
          <select className={FIELD} value={place} onChange={(e) => setPlace(e.target.value)}>
            {places.map((n) => (
              <option key={String(n.id)} value={String(n.id)}>
                {n.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input type="checkbox" checked={gone} onChange={(e) => setGone(e.target.checked)} />
          {t("hold.showWrittenOff")}
        </label>
        <span className="flex-1" />
        <Button variant="primary" onClick={() => setAdding((a) => !a)}>
          {t("hold.add")}
        </Button>
      </div>
      {adding && place && <AddItem api={api} place={BigInt(place)} onDone={() => setAdding(false)} />}
      {items.error && <p role="alert">{items.error.message}</p>}
      {items.data && (
        <section className={card} aria-label={t("hold.title")}>
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("hold.summary", { total: rows.length, held, free: rows.length - held })}</p>
          {rows.length === 0 ? (
            <p className="py-2 text-sm">{t("hold.placeNone")}</p>
          ) : (
            <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
              {rows.map((i) => (
                <li key={String(i.id)} className="flex items-start justify-between gap-3 py-2">
                  <div className="min-w-0">
                    <p className="font-medium">{itemName(i)}</p>
                    <p className="text-xs text-slate-600 dark:text-slate-400">{[t(KIND_WORD[i.kind]), i.place, i.serial, holderText(i, t)].filter(Boolean).join(" · ")}</p>
                  </div>
                  {i.holding ? (
                    <HandBackActions api={api} holdingId={i.holding.id} label={i.label} />
                  ) : (
                    <StatusChip tone={i.archived || i.last_status === HoldingStatus.NotReturned ? "bad" : "wait"}>{holderText(i, t)}</StatusChip>
                  )}
                </li>
              ))}
            </ul>
          )}
          <p className="mt-2 text-xs text-slate-500">{t("hold.giveHelp")}</p>
        </section>
      )}
    </div>
  );
}

export function HeldItemsPage() {
  const { api } = useAuth();
  const nodes = useNodes(true);
  const places = (nodes.data ?? []).filter((n) => !n.archived && [NodeKindKey.LegalEntity, NodeKindKey.Location, NodeKindKey.HeadOffice].includes(n.kind));
  const start = useStartPlace(places, nodes.data ?? []);
  if (!api || !nodes.data) return null;
  return <HeldItemsScreen api={api} places={places} start={start} />;
}

/** Me: the items you hold, and "I have it". */
export function MyHoldingsScreen({ api }: { api: Pick<Api, "my_holdings" | "confirm_holding"> }) {
  const { t } = useT();
  const qc = useQueryClient();
  const mine = useQuery({ queryKey: [...HOLD_KEY, "mine"], queryFn: async () => ok(await api.my_holdings()), retry: false });
  const confirm = useMutation({
    mutationFn: async (id: bigint) => ok(await api.confirm_holding(id)),
    onSettled: () => qc.invalidateQueries({ queryKey: HOLD_KEY }),
  });
  const held = (mine.data ?? []).filter((h) => h.status === HoldingStatus.Held);
  if (held.length === 0) return null;
  return (
    <section aria-labelledby="my-items" className="mt-8">
      <h2 id="my-items" className="text-lg font-semibold">
        {t("hold.mine")}
      </h2>
      <ul className="mt-1 divide-y divide-slate-100 text-sm dark:divide-slate-900">
        {held.map((h) => (
          <li key={String(h.id)} className="flex items-center justify-between gap-3 py-2">
            <div className="min-w-0">
              <p className="font-medium">{itemName(h)}</p>
              <p className="text-xs text-slate-600 dark:text-slate-400">{[t(KIND_WORD[h.kind]), h.place, t("hold.givenOn", { date: shortDate(h.given_on) })].join(" · ")}</p>
            </div>
            {h.confirmed_at_ns !== undefined ? (
              <StatusChip tone="good">{t("hold.confirmed")}</StatusChip>
            ) : (
              <Button disabled={confirm.isPending} onClick={() => confirm.mutate(h.id)} aria-label={t("hold.haveItFor", { item: h.label })}>
                {t("hold.haveIt")}
              </Button>
            )}
          </li>
        ))}
      </ul>
      <p className="mt-1 text-xs text-slate-500">{t("hold.mineHelp")}</p>
    </section>
  );
}

export function MyHoldings() {
  const { api } = useAuth();
  if (!api) return null;
  return <MyHoldingsScreen api={api} />;
}
