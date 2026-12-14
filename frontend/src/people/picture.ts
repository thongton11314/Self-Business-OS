// Profile pictures (#389): cropped square and shrunk in the browser to about
// 50 KB, so a top bar full of faces stays light. Safari decodes iPhone HEIC
// photos itself; elsewhere an undecodable picture gets a plain message.

/** The picture's side in pixels: sharp at twice the largest size shown. */
export const PICTURE_SIDE = 256;
/** About what a picture is shrunk to. */
export const TARGET_PICTURE_BYTES = 50 * 1024;
/** The canister refuses pictures over this (people::MAX_PICTURE_BYTES). */
export const MAX_PICTURE_BYTES = 100 * 1024;

type Canvas = {
  width: number;
  height: number;
  getContext(k: "2d"): { drawImage(i: CanvasImageSource, sx: number, sy: number, sw: number, sh: number, dx: number, dy: number, dw: number, dh: number): void } | null;
  toBlob(cb: (b: Blob | null) => void, type: string, q: number): void;
};
type Loaded = { image: CanvasImageSource; width: number; height: number };

export class PictureError extends Error {}

/** The centered square of a width x height image: [x, y, side]. */
export function centerSquare(width: number, height: number): [number, number, number] {
  const side = Math.min(width, height);
  return [Math.floor((width - side) / 2), Math.floor((height - side) / 2), side];
}

/** Crops the middle square, draws it at 256 px and lowers JPEG quality until it fits. */
export async function squarePicture(
  file: Blob,
  load: (b: Blob) => Promise<Loaded> = loadImage,
  makeCanvas: () => Canvas = () => document.createElement("canvas"),
): Promise<Blob> {
  if (file.size > 30 * 1024 * 1024) throw new PictureError("too big");
  let loaded: Loaded;
  try {
    loaded = await load(file);
  } catch {
    throw new PictureError("unreadable");
  }
  const [x, y, side] = centerSquare(loaded.width, loaded.height);
  const out = Math.min(PICTURE_SIDE, side);
  for (let attempt = 0; attempt < 6; attempt++) {
    const canvas = makeCanvas();
    canvas.width = out;
    canvas.height = out;
    canvas.getContext("2d")?.drawImage(loaded.image, x, y, side, side, 0, 0, out, out);
    const quality = Math.max(0.4, 0.85 - attempt * 0.09);
    const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", quality));
    if (blob && blob.size <= TARGET_PICTURE_BYTES) return blob;
    if (blob && attempt === 5 && blob.size <= MAX_PICTURE_BYTES) return blob;
  }
  throw new PictureError("too big");
}

async function loadImage(b: Blob): Promise<Loaded> {
  const image = await createImageBitmap(b);
  return { image, width: image.width, height: image.height };
}

/** "Thong Ton" → "TT"; one name → its first letter. */
export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  const first = [...parts[0]][0] ?? "";
  const last = parts.length > 1 ? ([...parts[parts.length - 1]][0] ?? "") : "";
  return (first + last).toUpperCase();
}
