// Search everything (#72; design doc module 14, mockup board 10). One box
// across people, customers, vendors, clients, bills, invoices, claims and
// files; the canister returns only what the caller may read.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HitKindKey, type SearchHit } from "../bindings/organization/organization";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";

type Path = "/admin/people" | "/sales" | "/bills" | "/expenses" | "/books";
export const KINDS: { kind: HitKindKey; label: string; to?: Path }[] = [
  { kind: HitKindKey.Person, label: "People", to: "/admin/people" },
  { kind: HitKindKey.Customer, label: "Customers", to: "/sales" },
  { kind: HitKindKey.Vendor, label: "Vendors", to: "/bills" },
  { kind: HitKindKey.Client, label: "Clients", to: "/bills" },
  { kind: HitKindKey.Bill, label: "Bills", to: "/bills" },
  { kind: HitKindKey.Invoice, label: "Invoices", to: "/bills" },
  { kind: HitKindKey.Claim, label: "Expense claims", to: "/expenses" },
  { kind: HitKindKey.File, label: "Files" },
];

export function SearchPage() {
  const { api } = useAuth();
  return (
    <section className="max-w-3xl space-y-6">
      <h1 className="text-2xl font-semibold">Search</h1>
      {api ? <SearchView api={api} /> : <p className="text-slate-500">Loading…</p>}
    </section>
  );
}

export function SearchView({ api }: { api: Pick<Api, "search_everything"> }) {
  const [draft, setDraft] = useState("");
  const [text, setText] = useState("");
  const q = useQuery({ queryKey: ["search", text], enabled: text.length >= 2, queryFn: async () => ok(await api.search_everything(text)), retry: false });
  return (
    <>
      <form
        role="search"
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          setText(draft.trim());
        }}
      >
        <input
          aria-label="Search everything"
          className={`${input} flex-1`}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="A name, a vendor, an amount like 1,250.00, a file name"
        />
        <button type="submit" className="rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700" disabled={draft.trim().length < 2}>
          Search
        </button>
      </form>
      {q.isFetching && <p className="text-slate-500">Searching…</p>}
      {q.isError && <p className="text-slate-500">The search failed: {q.error.message}</p>}
      {q.data && <Results hits={q.data} />}
    </>
  );
}

export function Results({ hits }: { hits: readonly SearchHit[] }) {
  if (hits.length === 0) return <p className={card}>Nothing you can see matches.</p>;
  return (
    <div className="space-y-4">
      {KINDS.map(({ kind, label, to }) => {
        const group = hits.filter((h) => h.kind === kind);
        if (group.length === 0) return null;
        return (
          <section key={kind} aria-label={label} className={card}>
            <h2 className="text-xs uppercase tracking-wide text-slate-500">{label}</h2>
            <ul className="mt-1 divide-y divide-slate-100 dark:divide-slate-800">
              {group.map((h) => (
                <li key={`${kind}-${h.id}`} className="py-2">
                  {to ? (
                    <Link to={to} className="font-medium underline-offset-2 hover:underline">
                      {h.title}
                    </Link>
                  ) : (
                    <span className="font-medium">{h.title}</span>
                  )}
                  {h.detail && <span className="ml-2 text-sm text-slate-500">{h.detail}</span>}
                </li>
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}
