// Expense claims with receipt photos (#83; design doc module 6, mockup boards 5
// and 23). Staff snap a receipt, fill in amount, date, vendor, category, client
// and location, keep a draft and submit it; a receipt is required over $75.
// Reviewers (location managers, accountants, controllers, the owner) see claims
// waiting at their places and send one back with a note. USD only.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { readReceipt } from "../assistant/drafts";
import { useState } from "react";
import { downloadFile, uploadFile } from "../api/files";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AskOutcome, ClaimStatus, type ReceiptDraft, type ClaimCategoryView, type ClaimInputView, type ClaimView, type NodeView } from "../bindings/organization/organization";
import { useMe, useNodes } from "../shell/data";
import { AccessMode, NodeKindKey, RoleKey } from "../bindings/organization/organization";
import { PettyCash, type PettyCashActions } from "./PettyCash";
import { dollars, parseDollars } from "./AdminPage";

const input = "w-full rounded-md border border-slate-300 px-2 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-3 py-1.5 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-semibold text-white hover:bg-teal-700 disabled:opacity-60";

export const RECEIPT_REQUIRED_OVER_CENTS = 7_500n;

const statusText: Record<ClaimStatus, string> = {
  [ClaimStatus.Draft]: "Draft",
  [ClaimStatus.Submitted]: "Submitted",
  [ClaimStatus.SentBack]: "Sent back",
  [ClaimStatus.Approved]: "Approved",
  [ClaimStatus.Rejected]: "Rejected",
  [ClaimStatus.Reimbursed]: "Paid back",
};

const placeName = (nodes: readonly NodeView[], id: bigint) => nodes.find((n) => n.id === id)?.name ?? `Place ${id}`;
const today = () => new Date().toLocaleDateString("en-CA");

export function ExpensesPage() {
  const { api, files, principal } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true);
  const [now] = useState(() => Date.now());
  const places = useQuery({
    queryKey: ["my_time", principal, "places"],
    enabled: !!api,
    queryFn: async () => ok(await api!.my_time(BigInt(now - 86_400_000) * 1_000_000n, BigInt(now) * 1_000_000n)),
  });
  const mine = useQuery({
    queryKey: ["my_claims", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.my_claims()),
  });
  const review = useQuery({
    queryKey: ["claims_to_review", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.claims_to_review()),
    retry: false,
  });
  const refresh = () =>
    qc.invalidateQueries({
      predicate: (q) => ["my_claims", "claims_to_review"].includes(q.queryKey[0] as string),
    });
  const m = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onSettled: refresh,
  });
  const [editing, setEditing] = useState<ClaimView | "new" | undefined>();
  const petty = useQuery({
    queryKey: ["petty_cash", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.list_petty_cash(null)),
    retry: false,
  });
  // Accountants and the owner set up and top up petty cash (operate mode); the
  // canister decides, this only hides a form nobody else could use.
  const grants = useMe().data?.grants ?? [];
  const managesPetty = grants.some((g) => g.mode === AccessMode.Operate && (g.role === RoleKey.Owner || g.role === RoleKey.Accountant));
  const allNodes = nodes.data ?? [];
  const pettyPlaces = managesPetty ? allNodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived) : [];
  const pettyActions: PettyCashActions = {
    fund: async (id) => ok(await api!.petty_cash_fund(id)),
    open: (u, name) =>
      m.mutateAsync(async () => {
        const r = ok(await api!.open_petty_cash(u, name));
        await qc.invalidateQueries({ queryKey: ["petty_cash"] });
        return r;
      }),
    categories: async (u) => ok(await api!.claim_categories(u)),
    bankAccounts: async (u) => {
      const company = allNodes.find((n) => n.id === u)?.legal_entity_id;
      return company === undefined ? [] : ok(await api!.list_bank_accounts(company));
    },
    upload: files ? async (f, u) => (await uploadFile(api!, files, f, u)).fileId : undefined,
    purchase: async (p) => ok(await api!.add_petty_cash_purchase(p)),
    topUp: async (t) => ok(await api!.top_up_petty_cash(t)),
    count: async (f, c) => ok(await api!.count_petty_cash(f, c)),
    review: async (id) => ok(await api!.review_petty_cash_count(id)),
  };

  if (places.isLoading || mine.isLoading) return <p>Loading your expenses…</p>;
  const locations = [...new Set((places.data?.places ?? []).map((p) => p.place_id))];
  if (!places.data?.in_directory) {
    return (
      <section className="max-w-3xl space-y-2">
        <h1 className="text-2xl font-semibold">Expenses</h1>
        <p>You are not in the team directory yet. Ask HR to add you, then you can claim expenses.</p>
      </section>
    );
  }
  return (
    <section className="max-w-3xl space-y-8">
      <div className="flex items-center gap-3">
        <h1 className="text-2xl font-semibold">Expenses</h1>
        {!editing && (
          <button className={primary} onClick={() => setEditing("new")}>
            New claim
          </button>
        )}
      </div>
      {editing && (
        <ClaimForm
          claim={editing === "new" ? undefined : editing}
          locations={locations}
          nodes={nodes.data ?? []}
          loadCategories={async (loc) => ok(await api!.claim_categories(loc))}
          upload={async (file, loc) => (await uploadFile(api!, files!, file, loc)).fileId}
          readReceipt={(file, loc) => readReceipt(api!, file, loc)}
          onSave={(c, submit) =>
            m.mutateAsync(async () => {
              const id = ok(await api!.save_claim(c));
              const done = submit ? ok(await api!.submit_claim(id)) : undefined;
              setEditing(undefined);
              return done;
            })
          }
          onCancel={() => setEditing(undefined)}
        />
      )}
      <MyClaims claims={mine.data ?? []} nodes={nodes.data ?? []} onEdit={setEditing} onDelete={(id) => m.mutateAsync(async () => ok(await api!.delete_claim_draft(id)))} />
      {(review.data?.length ?? 0) > 0 && (
        <ReviewClaims
          claims={review.data!}
          nodes={nodes.data ?? []}
          onSendBack={(id, note) => m.mutateAsync(async () => ok(await api!.send_back_claim(id, note)))}
          onApprove={(id) => m.mutateAsync(async () => ok(await api!.approve_claim(id))) as Promise<ClaimView>}
          openReceipt={
            files
              ? async (fileId) => {
                  const blob = await downloadFile(api!, files, fileId);
                  return {
                    url: URL.createObjectURL(blob),
                    pdf: blob.type === "application/pdf",
                  };
                }
              : undefined
          }
        />
      )}
      {((petty.data?.length ?? 0) > 0 || pettyPlaces.length > 0) && <PettyCash funds={petty.data ?? []} units={pettyPlaces} actions={pettyActions} />}
    </section>
  );
}

export function ClaimForm({
  claim,
  locations,
  nodes,
  loadCategories,
  upload,
  readReceipt,
  onSave,
  onCancel,
}: {
  claim?: ClaimView;
  locations: readonly bigint[];
  nodes: readonly NodeView[];
  loadCategories: (location: bigint) => Promise<ClaimCategoryView[]>;
  upload: (file: File, location: bigint) => Promise<bigint>;
  /** Ask reads the receipt into the fields (#106); absent when Ask is unavailable. */
  readReceipt?: (file: File, location: bigint) => Promise<ReceiptDraft>;
  onSave: (c: ClaimInputView, submit: boolean) => Promise<unknown>;
  onCancel: () => void;
}) {
  const [location, setLocation] = useState<bigint | undefined>(claim?.location_id ?? locations[0]);
  const [spentOn, setSpentOn] = useState(claim?.spent_on ?? today());
  const [vendor, setVendor] = useState(claim?.vendor ?? "");
  const [amount, setAmount] = useState(claim ? (Number(claim.amount_cents) / 100).toFixed(2) : "");
  const [account, setAccount] = useState<string>(claim ? String(claim.account_id) : "");
  const [client, setClient] = useState(claim?.client_id !== undefined ? String(claim.client_id) : "");
  const [note, setNote] = useState(claim?.note ?? "");
  const [fileId, setFileId] = useState<bigint | undefined>(claim?.file_id);
  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();
  const [picked, setPicked] = useState<File>();
  const [prepared, setPrepared] = useState<string>();
  const cats = useQuery({
    queryKey: ["claim_categories", String(location)],
    enabled: location !== undefined,
    queryFn: () => loadCategories(location!),
  });

  const cents = parseDollars(amount);
  const needsReceipt = typeof cents === "bigint" && cents > RECEIPT_REQUIRED_OVER_CENTS && fileId === undefined;

  const pick = async (f: File | undefined) => {
    if (!f || location === undefined) return;
    setError(undefined);
    setBusy("Uploading the receipt…");
    setPicked(f);
    try {
      setFileId(await upload(f, location));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(undefined);
    }
  };
  const fill = async () => {
    if (!picked || location === undefined || !readReceipt) return;
    setError(undefined);
    setBusy("Reading the receipt…");
    try {
      const r = await readReceipt(picked, location);
      if (r.outcome !== AskOutcome.Answered) {
        setPrepared(r.message);
        return;
      }
      if (r.vendor) setVendor(r.vendor);
      if (r.amount_cents !== undefined) setAmount((Number(r.amount_cents) / 100).toFixed(2));
      if (r.spent_on) setSpentOn(r.spent_on);
      if (r.account_id !== undefined) setAccount(String(r.account_id));
      if (r.note) setNote(r.note);
      setPrepared("Filled in by Ask from the receipt. Check every field: nothing is saved until you save or submit.");
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(undefined);
    }
  };
  const save = async (submit: boolean) => {
    setError(undefined);
    if (location === undefined) return setError("Pick a location.");
    if (typeof cents !== "bigint" || cents <= 0n) return setError("Enter the amount in dollars, like 12.50.");
    if (!account) return setError("Pick a category.");
    if (!vendor.trim()) return setError("Say where you spent it.");
    if (submit && needsReceipt) return setError("A receipt is required for claims over $75.");
    setBusy(submit ? "Submitting…" : "Saving…");
    try {
      await onSave(
        {
          id: claim?.id,
          location_id: location,
          spent_on: spentOn,
          vendor: vendor.trim(),
          amount_cents: cents,
          account_id: BigInt(account),
          client_id: client.trim() ? BigInt(client.trim()) : undefined,
          note: note.trim() || undefined,
          file_id: fileId,
        },
        submit,
      );
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(undefined);
    }
  };
  return (
    <form aria-label="Expense claim" className="space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800" onSubmit={(e) => e.preventDefault()}>
      <h2 className="text-lg font-semibold">{claim ? "Change claim" : "New claim"}</h2>
      <label className="block text-sm">
        Receipt photo
        <input className="mt-1 block text-sm" type="file" accept="image/*,application/pdf" capture="environment" aria-label="Receipt photo" onChange={(e) => pick(e.target.files?.[0])} />
      </label>
      {fileId !== undefined && <p className="text-sm text-teal-700 dark:text-teal-300">Receipt attached.</p>}
      {picked && readReceipt && (
        <button type="button" className={button} disabled={!!busy} onClick={fill}>
          Fill in from the receipt
        </button>
      )}
      {prepared && (
        <p role="note" className="rounded-md bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {prepared}
        </p>
      )}
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="text-sm">
          Amount (USD)
          <input className={input} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
        </label>
        <label className="text-sm">
          Date
          <input className={input} type="date" value={spentOn} max={today()} onChange={(e) => setSpentOn(e.target.value)} />
        </label>
        <label className="text-sm">
          Vendor
          <input className={input} value={vendor} maxLength={120} onChange={(e) => setVendor(e.target.value)} />
        </label>
        <label className="text-sm">
          Location
          <select className={input} value={location === undefined ? "" : String(location)} onChange={(e) => setLocation(BigInt(e.target.value))}>
            {locations.map((l) => (
              <option key={String(l)} value={String(l)}>
                {placeName(nodes, l)}
              </option>
            ))}
          </select>
        </label>
        <label className="text-sm">
          Category
          <select className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
            <option value="">Pick one</option>
            {(cats.data ?? []).map((c) => (
              <option key={String(c.account_id)} value={String(c.account_id)}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label className="text-sm">
          Client number (optional)
          <input className={input} inputMode="numeric" value={client} onChange={(e) => setClient(e.target.value.replace(/\D/g, ""))} />
        </label>
      </div>
      <label className="block text-sm">
        Note (optional)
        <input className={input} value={note} maxLength={300} onChange={(e) => setNote(e.target.value)} />
      </label>
      {claim?.decision_note && <p className="text-sm text-amber-800 dark:text-amber-300">Sent back: {claim.decision_note}</p>}
      {needsReceipt && <p className="text-sm text-slate-600 dark:text-slate-400">Claims over $75 need a receipt before you submit.</p>}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={primary} disabled={!!busy} onClick={() => save(true)}>
          Submit
        </button>
        <button type="button" className={button} disabled={!!busy} onClick={() => save(false)}>
          Save draft
        </button>
        <button type="button" className={button} disabled={!!busy} onClick={onCancel}>
          Cancel
        </button>
      </div>
      {busy && (
        <p role="status" className="text-sm">
          {busy}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

export function MyClaims({
  claims,
  nodes,
  onEdit,
  onDelete,
}: {
  claims: readonly ClaimView[];
  nodes: readonly NodeView[];
  onEdit: (c: ClaimView) => void;
  onDelete: (id: bigint) => Promise<unknown>;
}) {
  return (
    <section aria-labelledby="my-claims" className="space-y-2">
      <h2 id="my-claims" className="text-lg font-semibold">
        My claims
      </h2>
      {claims.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">No claims yet.</p>
      ) : (
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          {claims.map((c) => (
            <li key={String(c.id)} className="flex flex-wrap items-center gap-2 py-2 text-sm">
              <span className="font-medium">{dollars(c.amount_cents)}</span>
              <span>
                {c.vendor} · {c.spent_on} · {c.account_name} · {placeName(nodes, c.location_id)}
              </span>
              <span className="rounded bg-slate-100 px-1 dark:bg-slate-800">{statusText[c.status]}</span>
              {c.duplicate_receipt_of !== undefined && <span className="text-amber-700 dark:text-amber-300">Same receipt as claim {String(c.duplicate_receipt_of)}</span>}
              {c.decision_note && <span className="w-full text-amber-800 dark:text-amber-300">Note: {c.decision_note}</span>}
              {(c.status === ClaimStatus.Draft || c.status === ClaimStatus.SentBack) && (
                <button className={button} onClick={() => onEdit(c)}>
                  {c.status === ClaimStatus.Draft ? "Finish" : "Fix and resubmit"}
                </button>
              )}
              {c.status === ClaimStatus.Draft && (
                <button className={button} onClick={() => onDelete(c.id)}>
                  Delete
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

type ReviewProps = {
  nodes: readonly NodeView[];
  onSendBack: (id: bigint, note: string) => Promise<unknown>;
  onApprove: (id: bigint) => Promise<ClaimView>;
  openReceipt?: (fileId: bigint) => Promise<{ url: string; pdf: boolean }>;
};

export function ReviewClaims({ claims, ...props }: ReviewProps & { claims: readonly ClaimView[] }) {
  return (
    <section aria-labelledby="review-claims" className="space-y-3">
      <h2 id="review-claims" className="text-lg font-semibold">
        Claims waiting for review
      </h2>
      {claims.map((c) => (
        <ReviewCard key={String(c.id)} c={c} {...props} />
      ))}
    </section>
  );
}

function ReviewCard({ c, nodes, onSendBack, onApprove, openReceipt }: ReviewProps & { c: ClaimView }) {
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [receipt, setReceipt] = useState<{ url: string; pdf: boolean }>();
  const approve = async () => {
    setError(undefined);
    try {
      const after = await onApprove(c.id);
      setDone(after.status === ClaimStatus.Approved ? "Approved. The reimbursement is in bills to pay." : "Approved up to your limit. It goes to someone with a higher limit.");
    } catch (e) {
      setError((e as Error).message);
    }
  };
  const send = async () => {
    setError(undefined);
    if (!note.trim()) return setError("Say what to fix when you send it back.");
    try {
      await onSendBack(c.id, note);
    } catch (e) {
      setError((e as Error).message);
    }
  };
  return (
    <article aria-label={`Claim from ${c.person_name}`} className="space-y-2 rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
      <p className="font-medium">
        {c.person_name} · {dollars(c.amount_cents)} · {c.vendor}
      </p>
      <p>
        {c.spent_on} · {c.account_name} · {placeName(nodes, c.location_id)}
        {c.file_id === undefined ? " · no receipt" : " · receipt attached"}
        {c.client_id !== undefined && ` · client ${String(c.client_id)}`}
      </p>
      {c.duplicate_receipt_of !== undefined && <p className="text-amber-700 dark:text-amber-300">This receipt is also on claim {String(c.duplicate_receipt_of)}.</p>}
      {c.note && <p className="text-slate-600 dark:text-slate-400">{c.note}</p>}
      {c.approvals.length > 0 && (
        <p className="text-slate-600 dark:text-slate-400">
          Approved so far by {c.approvals.length === 1 ? "one reviewer" : `${c.approvals.length} reviewers`} within their limit; it needs a higher limit.
        </p>
      )}
      {c.file_id !== undefined && openReceipt && !receipt && (
        <button
          className={button}
          onClick={async () => {
            try {
              setReceipt(await openReceipt(c.file_id!));
            } catch (e) {
              setError((e as Error).message);
            }
          }}
        >
          Show receipt
        </button>
      )}
      {receipt &&
        (receipt.pdf ? (
          <a className="text-teal-700 underline" href={receipt.url} target="_blank" rel="noreferrer">
            Open the receipt (PDF)
          </a>
        ) : (
          <img src={receipt.url} alt={`Receipt for ${c.vendor}`} className="max-h-80 rounded border border-slate-200 dark:border-slate-800" />
        ))}
      {done ? (
        <p role="status" className="text-teal-700 dark:text-teal-300">
          {done}
        </p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <button className={primary} onClick={approve}>
            Approve
          </button>
          <input
            className="rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900"
            aria-label={`Note for ${c.person_name}`}
            placeholder="What to fix"
            value={note}
            maxLength={300}
            onChange={(e) => setNote(e.target.value)}
          />
          <button className={button} onClick={send}>
            Send back
          </button>
        </div>
      )}
      {error && (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      )}
    </article>
  );
}
