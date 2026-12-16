// Share a company's files by a link that works for 1 to 7 days (#80; decision
// 0003 #14). Links can be turned off at once; every download attempt is logged.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ApiFailure, ok, type Api } from "../api/organization";
import { ShareLinkState, ShareOutcome, type ShareLinkView } from "../bindings/organization/organization";
import { button, input, primary, table, th } from "../books/style";
import { sizeText } from "./save";
import { RowActions } from "../ui/RowActions";

const STATE: Record<ShareLinkState, string> = {
  [ShareLinkState.Active]: "Active",
  [ShareLinkState.Expired]: "Expired",
  [ShareLinkState.Revoked]: "Turned off",
};
const OUTCOME: Record<ShareOutcome, string> = {
  [ShareOutcome.Downloaded]: "Downloaded",
  [ShareOutcome.Expired]: "Refused: expired",
  [ShareOutcome.Revoked]: "Refused: turned off",
  [ShareOutcome.NotInLink]: "Refused: not in the link",
};

/** A canister time (ns) as a local date and time. */
export function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString();
}

function errText(e: unknown) {
  return e instanceof ApiFailure ? e.message : "Couldn't reach Business OS. Try again.";
}

export function ShareFilesTab({ api, entity }: { api: Api; entity: bigint }) {
  const qc = useQueryClient();
  const files = useQuery({ queryKey: ["company-files", String(entity)], queryFn: async () => ok(await api.company_files(entity, null, 200)) });
  const links = useQuery({ queryKey: ["share-links", String(entity)], queryFn: async () => ok(await api.list_share_links(entity)) });
  const [picked, setPicked] = useState<Set<bigint>>(new Set());
  const [label, setLabel] = useState("");
  const [days, setDays] = useState(7);
  const [made, setMade] = useState<string>();
  const [error, setError] = useState<string>();
  const create = useMutation({
    mutationFn: async () =>
      ok(
        await api.create_share_link({
          legal_entity_id: entity,
          label,
          file_ids: BigUint64Array.from(picked),
          days,
          app_origin: window.location.origin,
        }),
      ),
    onSuccess: (r) => {
      setMade(r.link);
      setPicked(new Set());
      setLabel("");
      setError(undefined);
      qc.invalidateQueries({ queryKey: ["share-links"] });
    },
    onError: (e) => setError(errText(e)),
  });
  const toggle = (id: bigint) => {
    const next = new Set(picked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setPicked(next);
  };

  return (
    <div className="space-y-6">
      <section aria-label="New share link">
        <h2 className="text-lg font-semibold">Share files</h2>
        <p className="text-sm text-slate-600 dark:text-slate-400">The person you send the link to signs in (no account needed) and can download for up to 7 days. You can turn it off any time.</p>
        <ul className="mt-2 max-h-64 overflow-y-auto rounded-md border border-slate-200 p-2 text-sm dark:border-slate-800">
          {(files.data ?? []).map((f) => (
            <li key={String(f.id)}>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={picked.has(f.id)} onChange={() => toggle(f.id)} />
                {f.name} <span className="text-slate-500">({sizeText(f.size)})</span>
              </label>
            </li>
          ))}
          {files.data?.length === 0 && <li className="text-slate-500">No files uploaded yet.</li>}
        </ul>
        <form
          className="mt-2 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            create.mutate();
          }}
        >
          <label className="text-sm">
            Name <input className={input} placeholder="2026 tax files" value={label} onChange={(e) => setLabel(e.target.value)} />
          </label>
          <label className="text-sm">
            Works for{" "}
            <select className={input} value={days} onChange={(e) => setDays(Number(e.target.value))}>
              {[1, 2, 3, 4, 5, 6, 7].map((d) => (
                <option key={d} value={d}>
                  {d} {d === 1 ? "day" : "days"}
                </option>
              ))}
            </select>
          </label>
          <button className={primary} disabled={!picked.size || !label.trim() || create.isPending}>
            Make link ({picked.size} {picked.size === 1 ? "file" : "files"})
          </button>
        </form>
        {made && (
          <p className="mt-2 break-all text-sm">
            Link (shown once): <code>{made}</code>{" "}
            <button className={button} onClick={() => navigator.clipboard?.writeText(made)}>
              Copy
            </button>
          </p>
        )}
        {error && (
          <p role="alert" className="mt-2 text-sm text-red-600">
            {error}
          </p>
        )}
      </section>
      <section aria-label="Share links">
        <h2 className="text-lg font-semibold">Links</h2>
        <table className={`${table} mt-2`}>
          <thead>
            <tr>
              <th className={th}>Name</th>
              <th className={th}>Files</th>
              <th className={th}>Expires</th>
              <th className={th}>State</th>
              <th className={`${th} text-right`}>Downloads</th>
              <th className={th} />
            </tr>
          </thead>
          <tbody>
            {(links.data ?? []).map((l) => (
              <LinkRow key={String(l.id)} api={api} link={l} />
            ))}
            {links.data?.length === 0 && (
              <tr>
                <td colSpan={6} className="py-2 text-slate-500">
                  No links yet.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </section>
    </div>
  );
}

function LinkRow({ api, link }: { api: Api; link: ShareLinkView }) {
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const log = useQuery({ queryKey: ["share-log", String(link.id)], enabled: open, queryFn: async () => ok(await api.share_link_log(link.id)) });
  const revoke = useMutation({
    mutationFn: async () => ok(await api.revoke_share_link(link.id)),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["share-links"] }),
  });
  return (
    <>
      <tr className="border-t border-slate-100 dark:border-slate-800">
        <td className="py-1">{link.label}</td>
        <td>{link.files.map((f) => f.name).join(", ")}</td>
        <td>{when(link.expires_at_ns)}</td>
        <td>{STATE[link.state]}</td>
        <td className="text-right tabular-nums">
          {link.downloads}
          {link.refused > 0 && <span className="ml-1 text-red-600">({link.refused} refused)</span>}
        </td>
        <td className="text-right">
          <RowActions>
            <button className={button} onClick={() => setOpen(!open)}>
              {open ? "Hide log" : "Log"}
            </button>
            {link.state === ShareLinkState.Active && (
              <button className={button} disabled={revoke.isPending} onClick={() => revoke.mutate()}>
                Turn off
              </button>
            )}
          </RowActions>
        </td>
      </tr>
      {open && (
        <tr>
          <td colSpan={6} className="bg-slate-50 p-2 text-sm dark:bg-slate-900">
            {(log.data ?? []).map((a, i) => (
              <p key={i}>
                {when(a.at_ns)}: {OUTCOME[a.outcome]} {a.file_name ?? ""} <span className="text-slate-500">by {a.principal}</span>
              </p>
            ))}
            {log.data?.length === 0 && <p className="text-slate-500">Nobody has used this link yet.</p>}
          </td>
        </tr>
      )}
    </>
  );
}
