// The app frame: top bar with the scope switcher, a side menu on desktop and a
// bottom bar on phones, both shaped by role (decision 0016). The desktop menu
// is grouped by what you do (#386, decision 0044).
import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { NodeKindKey } from "../bindings/organization/enums";
import type { RoleKey } from "../bindings/organization/organization";
import { menuGroups, phoneBar, type SubId } from "../nav/menus";
import { Logo } from "./Logo";
import { ThemeToggle } from "./ThemeToggle";
import { useT, type MessageKey } from "../i18n";

export interface ShellViewProps {
  roles: readonly RoleKey[];
  scopes: { id: bigint; label: string; name?: string; kind?: NodeKindKey; depth?: number }[];
  scope?: bigint;
  onScope(id: bigint): void;
  onSignOut(): void;
  /** The Ask side panel (#388): open state, the toggle, and the panel itself. */
  askOpen?: boolean;
  onAsk?(): void;
  askPanel?: ReactNode;
  /** The signed-in person's face, linking to My profile (#389). */
  avatar?: ReactNode;
  /** Pin this screen (#391). */
  pin?: ReactNode;
  /** Menu items to leave out: technical settings for an owner while there is an Admin (0051). */
  hide?: readonly SubId[];
  children: ReactNode;
}

const linkClass = "block rounded-md px-3 py-2 text-sm text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800";
const subClass = "block rounded-md px-3 py-1.5 text-sm text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800";
const activeClass = "bg-teal-50 font-medium text-teal-800 dark:bg-teal-950 dark:text-teal-200";

/**
 * "Company: The One Nail Bar": each switcher entry says what kind of place it is,
 * since a company and its locations often share a name (#366). Deeper places are
 * indented with figure spaces, which phones keep in the native picker.
 */
export function scopeLabel(s: ShellViewProps["scopes"][number], t: ReturnType<typeof useT>["t"]): string {
  if (!s.kind || !s.name) return s.label;
  return "\u2007\u2007".repeat(s.depth ?? 0) + t("scope.option", { kind: t(KIND_LABEL[s.kind]), name: s.name });
}

const KIND_LABEL: Record<NodeKindKey, MessageKey> = {
  [NodeKindKey.Organization]: "scope.kind.Organization",
  [NodeKindKey.LegalEntity]: "scope.kind.LegalEntity",
  [NodeKindKey.HoldingOffice]: "scope.kind.HoldingOffice",
  [NodeKindKey.HeadOffice]: "scope.kind.HeadOffice",
  [NodeKindKey.Region]: "scope.kind.Region",
  [NodeKindKey.District]: "scope.kind.District",
  [NodeKindKey.Location]: "scope.kind.Location",
};

export function ShellView({ roles, scopes, scope, onScope, onSignOut, askOpen, onAsk, askPanel, avatar, pin, hide, children }: ShellViewProps) {
  const groups = menuGroups(roles, undefined, hide);
  const bar = phoneBar(roles);
  const { t } = useT();
  const label = (id: string) => t(`menu.${id}` as MessageKey);
  return (
    <div className="min-h-screen bg-white text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <header className="sticky top-0 z-10 flex items-center gap-2 border-b border-slate-200 bg-white/90 px-4 py-2 backdrop-blur dark:border-slate-800 dark:bg-slate-950/90">
        <Logo />
        <span className="hidden font-semibold sm:inline">{t("app.name")}</span>
        {scopes.length > 0 && (
          <label className="flex min-w-0 items-center gap-2 text-sm sm:ml-2">
            <span className="sr-only">{t("shell.scope")}</span>
            <select
              aria-label={t("shell.scope")}
              className="w-full max-w-[11rem] truncate rounded-md border border-slate-300 bg-white px-2 py-1 sm:w-auto sm:max-w-none dark:border-slate-700 dark:bg-slate-900"
              value={scope?.toString() ?? ""}
              onChange={(e) => onScope(BigInt(e.target.value))}
            >
              {scopes.map((s) => (
                <option key={s.id.toString()} value={s.id.toString()}>
                  {scopeLabel(s, t)}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="ml-auto flex shrink-0 items-center gap-1">
          <Link to="/search" className="hidden rounded-md px-2 py-1 text-sm sm:inline text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800">
            {t("shell.search")}
          </Link>
          {onAsk ? (
            <button
              id="ask-button"
              type="button"
              aria-expanded={!!askOpen}
              onClick={onAsk}
              className="hidden rounded-md px-2 py-1 text-sm text-slate-600 hover:bg-slate-100 md:inline dark:text-slate-300 dark:hover:bg-slate-800"
            >
              {t("shell.ask")} <kbd className="ml-1 text-xs text-slate-600 dark:text-slate-400">⌘K</kbd>
            </button>
          ) : (
            <Link to="/ask" className="hidden rounded-md px-2 py-1 text-sm text-slate-600 hover:bg-slate-100 md:inline dark:text-slate-300 dark:hover:bg-slate-800">
              {t("shell.ask")} <kbd className="ml-1 text-xs text-slate-600 dark:text-slate-400">⌘K</kbd>
            </Link>
          )}
          {pin}
          <span className="hidden sm:inline">
            <ThemeToggle />
          </span>
          {avatar && (
            <Link to="/me" title={t("profile.myProfile")} className="rounded-full p-0.5 hover:ring-2 hover:ring-teal-300">
              {/* The initials are decoration; the link's name is the hidden text. */}
              <span aria-hidden="true">{avatar}</span>
              <span className="sr-only">{t("profile.myProfile")}</span>
            </Link>
          )}
          <button
            type="button"
            onClick={onSignOut}
            className="hidden whitespace-nowrap rounded-md px-2 py-1 text-sm text-slate-600 hover:bg-slate-100 sm:inline dark:text-slate-300 dark:hover:bg-slate-800"
          >
            {t("shell.signOut")}
          </button>
          <PhoneMenu onSignOut={onSignOut} />
        </div>
      </header>
      <div className="flex">
        <nav aria-label={t("shell.mainMenu")} className="hidden w-56 shrink-0 border-r border-slate-200 p-3 md:block dark:border-slate-800">
          <ul className="space-y-1">
            {groups.map((g) => (
              <li key={g.id}>
                <Link to={g.path} className={linkClass} activeProps={{ className: activeClass }} activeOptions={{ exact: g.children.length > 0 }}>
                  {label(g.id)}
                </Link>
                {g.children.length > 0 && (
                  <ul className="mb-1 ml-3 border-l border-slate-200 pl-2 dark:border-slate-800">
                    {g.children.map((c) => (
                      <li key={c.id}>
                        <Link to={c.path} className={subClass} activeProps={{ className: activeClass }}>
                          {label(`sub.${c.id}`)}
                        </Link>
                      </li>
                    ))}
                  </ul>
                )}
              </li>
            ))}
          </ul>
        </nav>
        <main className="min-w-0 flex-1 p-4 pb-24 md:p-8">{children}</main>
        {askPanel}
      </div>
      <nav aria-label={t("shell.bottomBar")} className="fixed inset-x-0 bottom-0 border-t border-slate-200 bg-white pb-[env(safe-area-inset-bottom)] md:hidden dark:border-slate-800 dark:bg-slate-950">
        <ul className="grid grid-cols-5">
          {bar.map((i) => (
            <li key={i.id}>
              <Link to={i.path} className="block py-3 text-center text-xs text-slate-600 dark:text-slate-300" activeProps={{ className: "font-semibold text-teal-700 dark:text-teal-300" }}>
                {label(i.id)}
              </Link>
            </li>
          ))}
        </ul>
      </nav>
    </div>
  );
}

/** On phones, Search, Dark/Light and Sign out sit in one menu so the top bar stays on one line (#426). */
function PhoneMenu({ onSignOut }: { onSignOut(): void }) {
  const { t } = useT();
  const item = "block w-full whitespace-nowrap rounded-md px-3 py-2 text-left text-sm hover:bg-slate-100 dark:hover:bg-slate-800";
  return (
    <details className="relative sm:hidden">
      <summary className="cursor-pointer list-none rounded-md px-2 py-1 text-sm text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800 [&::-webkit-details-marker]:hidden">
        {t("shell.menu")}
      </summary>
      <div className="absolute right-0 z-20 mt-1 w-44 rounded-md border border-slate-200 bg-white p-1 shadow-lg dark:border-slate-700 dark:bg-slate-900">
        <Link to="/search" className={item}>
          {t("shell.search")}
        </Link>
        <ThemeToggle className={item} />
        <button type="button" onClick={onSignOut} className={item}>
          {t("shell.signOut")}
        </button>
      </div>
    </details>
  );
}
