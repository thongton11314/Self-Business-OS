// Drafts from Ask (#106): the assistant prepares a journal or an invoice, and the
// normal form opens with it filled in. The draft waits here, in memory, between
// Ask and the form; nothing is stored until the person presses Save, and leaving
// the page drops it.
import type { Api } from "../api/organization";
import { ok } from "../api/organization";
import { IMAGE_TYPES, shrinkImage } from "../api/files";
import type { AskDraft, ReceiptDraft, ScenarioDraftView } from "../bindings/organization/organization";

type Kind = AskDraft["__kind__"];
let pending: AskDraft | undefined;

/** Keeps a draft for the form that is about to open. */
export function putDraft(d: AskDraft): void {
  pending = d;
}

/** Looks at the waiting draft of this kind without taking it. */
export function peekDraft<K extends Kind>(kind: K): Extract<AskDraft, { __kind__: K }> | undefined {
  return pending?.__kind__ === kind ? (pending as Extract<AskDraft, { __kind__: K }>) : undefined;
}

/** Takes the waiting draft of this kind; it opens once. */
export function takeDraft<K extends Kind>(kind: K): Extract<AskDraft, { __kind__: K }> | undefined {
  const d = peekDraft(kind);
  if (d) pending = undefined;
  return d;
}

let pendingScenario: ScenarioDraftView | undefined;

/** Keeps a what-if draft (#332) for the What-if tab that is about to open. */
export function putScenario(d: ScenarioDraftView): void {
  pendingScenario = d;
}

/** Takes the waiting what-if draft; it opens once. */
export function takeScenario(): ScenarioDraftView | undefined {
  const d = pendingScenario;
  pendingScenario = undefined;
  return d;
}

/** The draft a link opens: "/books?draft=journal" opens the journal draft. */
export function draftForLink(path: string, drafts: readonly AskDraft[]): AskDraft | undefined {
  const want = new URLSearchParams(path.split("?", 2)[1] ?? "").get("draft");
  return want ? drafts.find((d) => d.__kind__.toLowerCase() === want) : undefined;
}

/** Shown above a form that Ask filled in. */
export const PREPARED = "Prepared by Ask. Check every field: nothing is saved until you press Save.";

/** Sends a receipt to be read: photos are shrunk first, as for upload (1 MB at most). */
export async function readReceipt(api: Pick<Api, "draft_claim_from_receipt">, file: File, location: bigint): Promise<ReceiptDraft> {
  const image = IMAGE_TYPES.includes(file.type);
  const blob = image ? await shrinkImage(file) : file;
  if (blob.size > 1_000_000) throw new Error("This file is too large to read. Fill in the claim by hand.");
  const bytes = new Uint8Array(await blob.arrayBuffer());
  return ok(await api.draft_claim_from_receipt({ location_id: location, mime: image ? "image/jpeg" : file.type, bytes }));
}
