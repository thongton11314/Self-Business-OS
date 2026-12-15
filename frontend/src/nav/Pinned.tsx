// Pin this screen, and the Pinned and Recent lists on Home and Search (#391).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { RoleKey } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { canOpen, recentOf, toggled, type Place } from "./pins";

type PinApi = Pick<Api, "my_pins" | "set_pins">;

export function usePins(api?: PinApi) {
  const auth = useAuth();
  const source = api ?? auth.api;
  const qc = useQueryClient();
  const key = ["my_pins", auth.principal];
  const q = useQuery({ queryKey: key, enabled: !!source, retry: false, queryFn: async () => ok(await source!.my_pins()) as Place[] });
  const save = useMutation({
    mutationFn: async (next: Place[]) => ok(await source!.set_pins(next)),
    onMutate: (next) => qc.setQueryData(key, next),
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  return { pins: q.data ?? [], set: (next: Place[]) => save.mutateAsync(next) };
}

/** The top bar's pin: on when this screen is pinned. */
export function PinButton({ place, pins, onChange }: { place?: Place; pins: readonly Place[]; onChange: (next: Place[]) => unknown }) {
  const { t } = useT();
  if (!place) return null;
  const on = pins.some((p) => p.path === place.path);
  return (
    <button
      type="button"
      aria-pressed={on}
      title={on ? t("pins.unpin", { name: place.title }) : t("pins.pin", { name: place.title })}
      aria-label={on ? t("pins.unpin", { name: place.title }) : t("pins.pin", { name: place.title })}
      onClick={() => void onChange(toggled(pins, place))}
      className={`rounded-md px-2 py-1 text-sm hover:bg-slate-100 dark:hover:bg-slate-800 ${on ? "text-teal-700 dark:text-teal-300" : "text-slate-500"}`}
    >
      {on ? "★" : "☆"}
    </button>
  );
}

const linkCls = "block rounded-md border border-slate-200 px-3 py-2 text-sm hover:bg-slate-50 dark:border-slate-800 dark:hover:bg-slate-900";

/** Pinned, then Recent, each only for screens these roles still open. */
export function PinnedAndRecent({ pins, recent, roles }: { pins: readonly Place[]; recent: readonly Place[]; roles: readonly RoleKey[] }) {
  const { t } = useT();
  const pinned = pins.filter((p) => canOpen(p.path, roles));
  const pinnedPaths = new Set(pinned.map((p) => p.path));
  const lately = recent.filter((p) => canOpen(p.path, roles) && !pinnedPaths.has(p.path));
  if (pinned.length === 0 && lately.length === 0) return null;
  const list = (items: readonly Place[]) => (
    <ul className="grid gap-2 sm:grid-cols-3">
      {items.map((p) => (
        <li key={p.path}>
          <Link to={p.path} className={linkCls}>
            {p.title}
          </Link>
        </li>
      ))}
    </ul>
  );
  return (
    <div className="space-y-3">
      {pinned.length > 0 && (
        <section aria-label={t("pins.pinned")}>
          <h2 className="mb-2 text-xs uppercase tracking-wide text-slate-500">{t("pins.pinned")}</h2>
          {list(pinned)}
        </section>
      )}
      {lately.length > 0 && (
        <section aria-label={t("pins.recent")}>
          <h2 className="mb-2 text-xs uppercase tracking-wide text-slate-500">{t("pins.recent")}</h2>
          {list(lately)}
        </section>
      )}
    </div>
  );
}

/** Pinned and Recent for the signed-in person. */
export function MyPlaces({ roles }: { roles: readonly RoleKey[] }) {
  const { principal } = useAuth();
  const { pins } = usePins();
  return <PinnedAndRecent pins={pins} recent={recentOf(principal)} roles={roles} />;
}
