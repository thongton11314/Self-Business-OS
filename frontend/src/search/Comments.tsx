// Comments with @mentions on a record (#72; design doc module 14). Anyone who
// can read the record reads and adds comments; each person named gets a task,
// if they can read the record too (the canister checks).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { PersonView } from "../bindings/organization/organization";
import { when } from "./AuditPage";
import { useT } from "../i18n";

const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";
export const MAX_BODY = 2000;

export function Comments({ api, record }: { api: Pick<Api, "comments" | "add_comment" | "list_people">; record: string }) {
  const { t, tn } = useT();
  const qc = useQueryClient();
  const list = useQuery({ queryKey: ["comments", record], queryFn: async () => ok(await api.comments(record)), retry: false });
  // Who can be named: people who have signed in. Without people.read, nobody.
  const people = useQuery({
    queryKey: ["people", "mention"],
    queryFn: async () => {
      const r = await api.list_people(null);
      return "Ok" in r ? r.Ok.filter((p) => p.principal !== undefined) : [];
    },
    retry: false,
  });
  const [body, setBody] = useState("");
  const [named, setNamed] = useState<PersonView[]>([]);
  const [told, setTold] = useState<string>();
  const add = useMutation({
    mutationFn: async () => ok(await api.add_comment(record, body, BigUint64Array.from(named.map((p) => p.id)))),
    onSuccess: (r) => {
      setBody("");
      setNamed([]);
      setTold(named.length > 0 ? tn("comments.told", named.length, { told: r.told }) : undefined);
      void qc.invalidateQueries({ queryKey: ["comments", record] });
    },
  });
  const choices = (people.data ?? []).filter((p) => !named.some((n) => n.id === p.id));
  return (
    <section aria-label={t("ask.comments")} className="space-y-2">
      <h3 className="text-sm font-semibold">{t("ask.comments")}</h3>
      {list.isError && <p className="text-sm text-slate-500">{t("ask.commentsCouldnTLoad")}</p>}
      {list.data?.length === 0 && <p className="text-sm text-slate-500">{t("ask.noCommentsYet")}</p>}
      <ul className="space-y-2">
        {list.data?.map((c) => (
          <li key={String(c.id)} className="text-sm">
            <p className="text-xs text-slate-500">
              {c.mine ? t("comments.you") : c.author_name} · {when(c.at_ns)}
            </p>
            <p className="whitespace-pre-wrap">{c.body}</p>
          </li>
        ))}
      </ul>
      <form
        className="space-y-2"
        onSubmit={(e) => {
          e.preventDefault();
          add.mutate();
        }}
      >
        <textarea aria-label={t("ask.newComment")} className={`${input} block w-full`} rows={2} maxLength={MAX_BODY} value={body} onChange={(e) => setBody(e.target.value)} />
        <div className="flex flex-wrap items-center gap-2 text-sm">
          {named.map((p) => (
            <button
              key={String(p.id)}
              type="button"
              className="rounded-full bg-teal-50 px-2 py-0.5 text-teal-800 dark:bg-teal-950 dark:text-teal-200"
              aria-label={t("comments.remove", { name: p.display_name })}
              onClick={() => setNamed(named.filter((n) => n.id !== p.id))}
            >
              @{p.display_name} ×
            </button>
          ))}
          {choices.length > 0 && (
            <select
              aria-label={t("ask.mentionSomeone")}
              className={input}
              value=""
              onChange={(e) => {
                const p = choices.find((c) => String(c.id) === e.target.value);
                if (p) {
                  setNamed([...named, p]);
                  if (!body.includes(`@${p.display_name}`)) setBody((b) => (b ? `${b} ` : "") + `@${p.display_name} `);
                }
              }}
            >
              <option value="">@ Mention…</option>
              {choices.map((p) => (
                <option key={String(p.id)} value={String(p.id)}>
                  {p.display_name}
                </option>
              ))}
            </select>
          )}
          <button type="submit" className={button} disabled={!body.trim() || add.isPending}>
            {t("ask.comment")}
          </button>
        </div>
        {add.isError && <p className="text-sm text-red-700">{add.error.message}</p>}
        {told && <p className="text-sm text-slate-500">{told}</p>}
      </form>
    </section>
  );
}
