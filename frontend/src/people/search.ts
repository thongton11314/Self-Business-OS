// Team search (#694): narrows the Team list as you type, by name, work email,
// work phone or sign-in ID. It filters only what `list_people` already returned,
// so it can never show someone, or match a field, the caller's grants don't reach.
import type { PersonView } from "../bindings/organization/organization";

/** Which field a search matched, so the row can say why it's listed. */
export type Matched = "name" | "email" | "phone" | "id";

type Searchable = Pick<PersonView, "display_name" | "work_email" | "work_phone" | "principal">;

/** Lower case without accents, so "nguyen" finds "Nguyễn" and "dao" finds "Đào". */
export function fold(s: string): string {
  return s
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[đĐ]/g, "d")
    .toLowerCase();
}

/** Phone search needs at least this many digits, so "1" doesn't list everyone. */
const PHONE_DIGITS = 3;
/** Sign-in ID search needs at least this many characters (one group of the ID), so a name like "ann" doesn't match random IDs. */
const ID_CHARS = 5;

/**
 * Why `p` matches `query`, or null when it doesn't. An empty query matches
 * everyone as "name". Name and email match on any part, case and accents
 * ignored; phone on its digits only; sign-in ID with dashes and spaces ignored.
 */
export function personMatch(p: Searchable, query: string): Matched | null {
  const q = fold(query.trim());
  if (q === "") return "name";
  if (fold(p.display_name).includes(q)) return "name";
  if (p.work_email && fold(p.work_email).includes(q)) return "email";
  const digits = q.replace(/\D/g, "");
  if (p.work_phone && digits.length >= PHONE_DIGITS && /^[\d\s()+.-]+$/.test(q) && p.work_phone.replace(/\D/g, "").includes(digits)) {
    return "phone";
  }
  const bare = q.replace(/[\s-]/g, "");
  if (p.principal && bare.length >= ID_CHARS && p.principal.toLowerCase().replace(/-/g, "").includes(bare)) return "id";
  return null;
}

/** The people matching `query`, in the same order, with what each matched on. */
export function searchPeople<P extends Searchable>(people: readonly P[], query: string): { person: P; matched: Matched }[] {
  const out: { person: P; matched: Matched }[] = [];
  for (const person of people) {
    const matched = personMatch(person, query);
    if (matched) out.push({ person, matched });
  }
  return out;
}
