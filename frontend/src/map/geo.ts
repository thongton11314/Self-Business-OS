// Web Mercator helpers for the open map and simple pin clustering (#102).

export interface Point {
  lat: number;
  lng: number;
}

/** World pixel position at a zoom level (256-pixel tiles). */
export function project(p: Point, zoom: number): { x: number; y: number } {
  const scale = 256 * 2 ** zoom;
  const s = Math.sin((Math.max(-85, Math.min(85, p.lat)) * Math.PI) / 180);
  return { x: ((p.lng + 180) / 360) * scale, y: (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * scale };
}

export function unproject(x: number, y: number, zoom: number): Point {
  const scale = 256 * 2 ** zoom;
  const lng = (x / scale) * 360 - 180;
  const n = Math.PI - (2 * Math.PI * y) / scale;
  return { lat: (180 / Math.PI) * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n))), lng };
}

/** The highest zoom (up to 15) at which every point fits in width × height. */
export function fitZoom(points: readonly Point[], width: number, height: number): number {
  if (points.length <= 1) return points.length ? 12 : 3;
  for (let z = 15; z > 1; z--) {
    const xs = points.map((p) => project(p, z));
    const w = Math.max(...xs.map((q) => q.x)) - Math.min(...xs.map((q) => q.x));
    const h = Math.max(...xs.map((q) => q.y)) - Math.min(...xs.map((q) => q.y));
    if (w <= width - 80 && h <= height - 80) return z;
  }
  return 2;
}

/** Groups points that sit within `cell` pixels of each other at a zoom. */
export function cluster<T extends Point>(points: readonly T[], zoom: number, cell = 48): T[][] {
  const groups = new Map<string, T[]>();
  for (const p of points) {
    const q = project(p, zoom);
    const k = `${Math.floor(q.x / cell)}:${Math.floor(q.y / cell)}`;
    groups.set(k, [...(groups.get(k) ?? []), p]);
  }
  return [...groups.values()];
}

export const fromE6 = (v: bigint | number) => Number(v) / 1e6;
export const toE6 = (v: number) => BigInt(Math.round(v * 1e6));
