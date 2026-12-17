// Names for sign-in IDs (#366): wherever people are listed by their sign-in,
// show the directory's name and work email instead. The directory read is the
// caller's own (`list_people`), so nobody sees a name or email they couldn't
// already see on the Team screen; without that access the short ID stays.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { PersonView } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { Avatar } from "./Avatar";

export interface PersonName {
  name: string;
  email?: string;
  /** Their profile picture (#389). */
  picture?: bigint;
}

/** Sign-in ID to name and work email, from the people the caller may see. */
export function namesByPrincipal(people: readonly PersonView[]): Map<string, PersonName> {
  const out = new Map<string, PersonName>();
  for (const p of people) {
    if (p.principal) out.set(p.principal, { name: p.display_name, email: p.work_email, picture: p.picture_file_id });
  }
  return out;
}

export function usePeopleNames(api?: Pick<Api, "list_people">): Map<string, PersonName> {
  const auth = useAuth();
  const source = api ?? auth.api;
  const q = useQuery({
    queryKey: ["people", "names", auth.principal],
    enabled: !!source,
    retry: false,
    queryFn: async () => {
      const r = await source!.list_people(null);
      return r.__kind__ === "Ok" ? namesByPrincipal(r.Ok) : new Map<string, PersonName>();
    },
  });
  return q.data ?? new Map();
}

/** "abcde…xyz" for a sign-in ID nobody has named. */
export function shortId(principal: string): string {
  return principal.length > 16 ? `${principal.slice(0, 5)}…${principal.slice(-3)}` : principal;
}

/** A person's name and email, the sign-in ID on hover; "You" marks the viewer. */
export function PersonLabel({ principal, names, me }: { principal: string; names: Map<string, PersonName>; me?: string }) {
  const { t } = useT();
  const n = names.get(principal);
  const you = me !== undefined && principal === me;
  const label = (
    <span title={principal}>
      {n ? <span className="font-medium">{n.name}</span> : <span className="font-mono text-xs">{shortId(principal)}</span>}
      {you && <span className="ml-1 text-xs text-slate-500">({t("people.you")})</span>}
      {n?.email && <span className="block text-xs text-slate-500">{n.email}</span>}
    </span>
  );
  if (n?.picture === undefined) return label;
  return (
    <span className="inline-flex items-center gap-2">
      <Avatar name={n.name} fileId={n.picture} size="sm" />
      {label}
    </span>
  );
}

/** The full sign-in ID with a Copy button (#692), for screens that manage access. */
export function SignInId({ principal }: { principal: string }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  return (
    <span className="mt-0.5 flex flex-wrap items-center gap-2">
      <code className="break-all font-mono text-xs text-slate-500" data-testid="sign-in-id">
        {principal}
      </code>
      <button
        type="button"
        className="rounded border border-slate-300 px-1.5 text-xs dark:border-slate-700"
        aria-label={t("people.copyIdFor", { id: shortId(principal) })}
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(principal);
            setCopied(true);
            setTimeout(() => setCopied(false), 2000);
          } catch {
            // No clipboard access: the ID above can still be selected by hand.
          }
        }}
      >
        {copied ? t("people.copied") : t("people.copyId")}
      </button>
    </span>
  );
}
