// Receipts and documents (#79; decision 0017 #2). Photos are shrunk in the
// browser to about 200 KB, then sent to the organization's files canister in
// 1 MiB chunks with a five-minute, single-use ticket from the organization
// canister. An interrupted upload resumes: asking again for the same file gets a
// fresh ticket, and the files canister says which chunks it already has.
import type { Identity } from "@icp-sdk/core/agent";
import { createActor, type Files } from "../bindings/files/files";
import { FileKind } from "../bindings/organization/enums";
import type { FileTicket } from "../bindings/organization/organization";
import { ok, type Api } from "./organization";
import { watchMaintenance } from "../shell/maintenance";

export type FilesApi = Pick<Files, "begin_upload" | "put_chunk" | "finish_upload" | "open_download" | "get_chunk">;
type OrgFiles = Pick<Api, "request_file_upload" | "request_file_download">;

export function filesApi(canisterId: string, identity: Identity): FilesApi {
  return watchMaintenance(createActor(canisterId, { agentOptions: { identity } }));
}

/** What a photo is shrunk to, about. */
export const TARGET_IMAGE_BYTES = 200 * 1024;
/** The canister refuses images larger than this. */
export const MAX_IMAGE_BYTES = 400 * 1024;
export const IMAGE_TYPES = ["image/jpeg", "image/png", "image/webp"];

/**
 * The scale for a photo of `bytes` so the JPEG lands near the target: pixel
 * count scales with bytes, so the side scales with the square root. Never
 * upscales, and keeps the long side at most 2000 px.
 */
export function shrinkScale(bytes: number, width: number, height: number, target = TARGET_IMAGE_BYTES): number {
  const bySize = Math.sqrt(target / Math.max(bytes, 1)) * 1.6;
  const bySide = 2000 / Math.max(width, height, 1);
  return Math.min(1, bySize, bySide);
}

type Canvas = {
  width: number;
  height: number;
  getContext(k: "2d"): { drawImage(i: CanvasImageSource, x: number, y: number, w: number, h: number): void } | null;
  toBlob(cb: (b: Blob | null) => void, type: string, q: number): void;
};

/** Draws the photo smaller and re-encodes it as JPEG, lowering quality until it fits. */
export async function shrinkImage(
  file: Blob,
  load: (b: Blob) => Promise<{ image: CanvasImageSource; width: number; height: number }> = loadImage,
  makeCanvas: () => Canvas = () => document.createElement("canvas"),
  target = TARGET_IMAGE_BYTES,
): Promise<Blob> {
  if (file.size <= target && file.type === "image/jpeg") return file;
  const { image, width, height } = await load(file);
  let scale = shrinkScale(file.size, width, height, target);
  for (let attempt = 0; attempt < 6; attempt++) {
    const canvas = makeCanvas();
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    canvas.getContext("2d")?.drawImage(image, 0, 0, canvas.width, canvas.height);
    const quality = Math.max(0.5, 0.82 - attempt * 0.08);
    const out = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", quality));
    if (out && out.size <= MAX_IMAGE_BYTES && (out.size <= target * 1.25 || attempt === 5)) return out;
    scale *= 0.8;
  }
  throw new Error("This photo could not be made small enough. Try a smaller one.");
}

async function loadImage(b: Blob) {
  const image = await createImageBitmap(b);
  return { image, width: image.width, height: image.height };
}

export async function sha256(bytes: Uint8Array): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
}

export type Uploaded = { fileId: bigint; size: number; alreadyStored: boolean };

/** Uploads a receipt or document for a place; photos are shrunk first. */
export async function uploadFile(
  org: OrgFiles,
  files: (canisterId: string) => FilesApi,
  file: File,
  nodeId: bigint,
  kind: FileKind = FileKind.Receipt,
  onProgress?: (sent: number, total: number) => void,
): Promise<Uploaded> {
  const image = IMAGE_TYPES.includes(file.type);
  const blob = image ? await shrinkImage(file) : file;
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const name = image ? file.name.replace(/\.[^.]*$/, "") + ".jpg" : file.name;
  const ticket: FileTicket = ok(
    await org.request_file_upload({
      node_id: nodeId,
      kind,
      name: name.slice(0, 120),
      mime: image ? "image/jpeg" : file.type,
      size: BigInt(bytes.length),
      sha256: await sha256(bytes),
    }),
  );
  if (ticket.already_stored) return { fileId: ticket.file_id, size: bytes.length, alreadyStored: true };
  if (!ticket.files_canister) throw new Error("The files canister is not set up yet.");
  const api = files(ticket.files_canister.toText());
  const start = ok(await api.begin_upload(ticket.ticket));
  const chunk = Number(start.chunk_bytes);
  const have = new Set(start.have);
  for (let i = 0; i < start.chunks; i++) {
    if (!have.has(i)) ok(await api.put_chunk(start.file_id, i, bytes.subarray(i * chunk, (i + 1) * chunk)));
    onProgress?.(Math.min((i + 1) * chunk, bytes.length), bytes.length);
  }
  ok(await api.finish_upload(start.file_id));
  return { fileId: start.file_id, size: bytes.length, alreadyStored: false };
}

/** Downloads a file the caller may read, as a Blob. */
/**
 * A `data:` address for an image the page shows. The site's Content-Security-Policy
 * allows `data:` images but not `blob:` ones (#424), so stored pictures and receipt
 * photos are shown this way; they stay in the page's memory only.
 */
export function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("The picture couldn't be read."));
    reader.readAsDataURL(blob);
  });
}

export async function downloadFile(org: OrgFiles, files: (canisterId: string) => FilesApi, fileId: bigint): Promise<Blob> {
  const ticket = ok(await org.request_file_download(fileId));
  if (!ticket.files_canister) throw new Error("The files canister is not set up yet.");
  const api = files(ticket.files_canister.toText());
  const open = ok(await api.open_download(ticket.ticket));
  const parts: Uint8Array[] = [];
  for (let i = 0; i < open.chunks; i++) parts.push(ok(await api.get_chunk(fileId, i)));
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  const got = await sha256(all);
  if (got.some((b, i) => b !== open.sha256[i])) throw new Error("The download was damaged. Try again.");
  return new Blob([all], { type: open.mime });
}
