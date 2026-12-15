/**
 * One request at a time per identical call (#455). While a call is running, the
 * same method with the same arguments gets the running call's result instead of
 * reaching the canister again. A double tap on any save button saves once, on
 * every screen, whether or not the button disables itself.
 */
export function onceInFlight<T extends object>(actor: T): T {
  const running = new Map<string, Promise<unknown>>();
  return new Proxy(actor, {
    get(target, prop, receiver) {
      const value = Reflect.get(target, prop, receiver);
      if (typeof value !== "function" || typeof prop !== "string") return value;
      return (...args: unknown[]) => {
        const key = `${prop}:${callKey(args)}`;
        const same = running.get(key);
        if (same) return same;
        const result: unknown = value.apply(target, args);
        if (!(result instanceof Promise)) return result;
        const shared = result.finally(() => running.delete(key));
        running.set(key, shared);
        return shared;
      };
    },
  });
}

/** The arguments as text: bigints, bytes and principals included. */
export function callKey(args: unknown[]): string {
  return JSON.stringify(args, (_k, v: unknown) => {
    if (typeof v === "bigint") return `${v}n`;
    if (v instanceof Uint8Array) return `bytes:${Array.from(v).join(",")}`;
    if (v instanceof ArrayBuffer) return `bytes:${Array.from(new Uint8Array(v)).join(",")}`;
    if (v && typeof v === "object" && "toText" in v && typeof (v as { toText: unknown }).toText === "function") {
      return `principal:${(v as { toText: () => string }).toText()}`;
    }
    return v;
  });
}
