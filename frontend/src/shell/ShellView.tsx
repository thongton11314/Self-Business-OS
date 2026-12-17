// The app frame: top bar with the scope switcher, a side menu on desktop and a
// bottom bar on phones, both shaped by role (decision 0016). The desktop menu
// is grouped by the work (#386, 0044; regrouped in 0067, board 60): only the
// group in use is open, with Pinned and Settings at the bottom.
import { Link, useRouterState } from "@tanstack/react-router";
import { Fragment, type ReactNode } from "react";
import { NodeKindKey } from "../bindings/organization/enums";
import type { RoleKey } from "../bindings/organization/organization";
import { AppLink } from "../nav/AppLink";
import { currentPlace, menuGroups, sectionHeadings, phoneBar, type MenuGroup, type SubId } from "../nav/menus";
import type { Place } from "../nav/pins";
import { Logo } from "./Logo";
import { ThemeToggle } from "./ThemeToggle";
import { askShortcut } from "./keys";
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
  /** Pinned screens this person can still open, shown at the bottom of the menu (0067). */
  pinned?: readonly Place[];
  /** How many things wait on this person, for Needs you in the menu and the phone bar (0078). */
  needsYou?: number;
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

/** Pinned screens the side menu lists (the rest stay on Home). */
export const MENU_PINS = 5;

export function ShellView({ roles, scopes, scope, onScope, onSignOut, askOpen, onAsk, askPanel, avatar, pin, hide, pinned = [], needsYou = 0, children }: ShellViewProps) {
  const groups = menuGroups(roles, undefined, hide);
  const loc = useRouterState({ select: (s) => s.location });
  const here = currentPlace(groups, loc.pathname, loc.searchStr ?? "");
  const work = groups.filter((g) => g.id !== "settings");
  const settings = groups.find((g) => g.id === "settings");
  const bar = phoneBar(roles);
  const { t } = useT();
  const label = (id: string) => t(`menu.${id}` as MessageKey);
  const current = scopes.find((s) => s.id === scope);
  const shortcut = askShortcut();
  return (
    <div className="flex min-h-screen flex-col bg-white text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <header className="sticky top-0 z-10 flex h-13 shrink-0 items-center gap-2 border-b border-slate-200 bg-white/90 px-4 backdrop-blur dark:border-slate-800 dark:bg-slate-950/90">
        <Logo />
        {/* The name shows only where it fits on one line (#508); the logo stands for it below. */}
        <span className="hidden whitespace-nowrap font-semibold lg:inline">{t("app.name")}</span>
        {scopes.length > 0 && (
          <label className="flex min-w-0 items-center gap-2 text-sm sm:ml-2">
            <span className="sr-only">{t("shell.scope")}</span>
            {/* Capped below 1280 px so a long name can't cover Search (#508); the full name is its title. */}
            <select
              aria-label={t("shell.scope")}
              title={current ? scopeLabel(current, t).trim() : undefined}
              className="h-9 w-full max-w-[11rem] truncate rounded-md border border-slate-300 bg-white px-2 sm:w-auto sm:max-w-[14rem] lg:max-w-[18rem] xl:max-w-none dark:border-slate-700 dark:bg-slate-900"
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
          <Link to="/search" className="hidden whitespace-nowrap h-9 items-center rounded-md px-2 text-sm sm:inline-flex text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800">
            {t("shell.search")}
          </Link>
          {onAsk ? (
            <button
              id="ask-button"
              type="button"
              aria-expanded={!!askOpen}
              onClick={onAsk}
              className="hidden h-9 items-center whitespace-nowrap rounded-md px-2 text-sm text-slate-600 hover:bg-slate-100 md:inline-flex dark:text-slate-300 dark:hover:bg-slate-800"
            >
              {t("shell.ask")} <kbd className="ml-1 whitespace-nowrap text-xs text-slate-600 dark:text-slate-400">{shortcut}</kbd>
            </button>
          ) : (
            <Link to="/ask" className="hidden h-9 items-center whitespace-nowrap rounded-md px-2 text-sm text-slate-600 hover:bg-slate-100 md:inline-flex dark:text-slate-300 dark:hover:bg-slate-800">
              {t("shell.ask")} <kbd className="ml-1 whitespace-nowrap text-xs text-slate-600 dark:text-slate-400">{shortcut}</kbd>
            </Link>
          )}
          {pin}
          <span className="hidden sm:inline">
            <ThemeToggle />
          </span>
          {avatar ? (
            <PictureMenu avatar={avatar} onSignOut={onSignOut} />
          ) : (
            <button
              type="button"
              onClick={onSignOut}
              className="hidden h-9 items-center whitespace-nowrap rounded-md px-2 text-sm text-slate-600 hover:bg-slate-100 sm:inline-flex dark:text-slate-300 dark:hover:bg-slate-800"
            >
              {t("shell.signOut")}
            </button>
          )}
          <PhoneMenu onSignOut={onSignOut} />
        </div>
      </header>
      {/* The menu runs the full height beside the content (#576, board 84). */}
      <div className="flex flex-1">
        <nav aria-label={t("shell.mainMenu")} className="hidden w-56 shrink-0 border-r border-slate-200 md:block dark:border-slate-800">
          <div className="sticky top-13 max-h-[calc(100vh-3.25rem)] overflow-y-auto p-3">
            <ul className="space-y-1">
              {work.map((g) => (
                <MenuGroupItem key={g.id} group={g} here={here} label={label} needsYou={needsYou} />
              ))}
            </ul>
            {pinned.length > 0 && (
              <div className="mt-4 border-t border-slate-200 pt-3 dark:border-slate-800">
                <h2 className="px-3 pb-1 text-xs uppercase tracking-wide text-slate-500">{t("pins.pinned")}</h2>
                <ul>
                  {pinned.slice(0, MENU_PINS).map((p) => (
                    <li key={p.path}>
                      <AppLink path={p.path} className={subClass}>
                        <span aria-hidden="true">★ </span>
                        {p.title}
                      </AppLink>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            {settings && (
              <ul className="mt-4 border-t border-slate-200 pt-3 dark:border-slate-800">
                <MenuGroupItem group={settings} here={here} label={label} />
              </ul>
            )}
          </div>
        </nav>
        <main className="min-w-0 flex-1 p-4 pb-24 md:px-8 md:py-6">
          {/* Content spans the width beside the menu (#576, board 84; was capped at 1320 px, #512). */}
          <div className="w-full">{children}</div>
        </main>
        {askPanel}
      </div>
      <nav aria-label={t("shell.bottomBar")} className="fixed inset-x-0 bottom-0 border-t border-slate-200 bg-white pb-[env(safe-area-inset-bottom)] md:hidden dark:border-slate-800 dark:bg-slate-950">
        <ul className="grid grid-cols-5">
          {bar.map((i) => (
            <li key={i.id}>
              {/* At least 44 px tall to tap (#648: was 40 px in iPhone Safari and Android Chrome). */}
              <Link
                to={i.path}
                className="flex min-h-11 items-center justify-center py-3 text-center text-xs text-slate-600 dark:text-slate-300"
                activeProps={{ className: "font-semibold text-teal-700 dark:text-teal-300" }}
              >
                {label(i.id)}
                {/* The count rides on Needs you, or on Home where Home carries the list (owners, board 103). */}
                {(i.id === "tasks" || (i.id === "home" && !bar.some((b) => b.id === "tasks"))) && <Count n={needsYou} />}
              </Link>
            </li>
          ))}
        </ul>
      </nav>
    </div>
  );
}

/**
 * One group: its link opens the group's first screen, and its items show only
 * while the group is in use, so the menu fits a laptop screen (0067).
 */
/** A small count beside a menu item; the list itself says the number in words, so screen readers skip it. */
function Count({ n }: { n: number }) {
  if (n <= 0) return null;
  return (
    <span aria-hidden="true" className="ml-1.5 inline-flex min-w-5 items-center justify-center rounded-full bg-teal-700 px-1.5 text-xs font-semibold text-white">
      {n > 99 ? "99+" : n}
    </span>
  );
}

function MenuGroupItem({ group: g, here, label, needsYou = 0 }: { group: MenuGroup; here: ReturnType<typeof currentPlace>; label: (id: string) => string; needsYou?: number }) {
  const open = here?.group === g.id;
  // A group with items is marked by its current item; one without is the screen itself.
  const current = open && g.children.length === 0;
  // Settings tabs sit under three headings (0102).
  const headings = sectionHeadings(g.children);
  const { t } = useT();
  return (
    <li>
      <AppLink path={g.path} className={`${linkClass} ${current ? activeClass : open ? "font-medium" : ""}`} current={current}>
        {label(g.id)}
      </AppLink>
      {open && g.children.length > 0 && (
        <ul className="mb-1 ml-3 border-l border-slate-200 pl-2 dark:border-slate-800">
          {g.children.map((c) => (
            <Fragment key={c.id}>
              {headings.has(c.id) && (
                <li className="px-3 pt-3 pb-1 text-xs font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400">{t(`settings.section.${headings.get(c.id)!}`)}</li>
              )}
              <li>
                <AppLink path={c.path} className={`${subClass} ${here?.sub === c.id ? activeClass : ""}`} current={here?.sub === c.id}>
                  {label(`sub.${c.id}`)}
                  {c.id === "needsYou" && <Count n={needsYou} />}
                </AppLink>
              </li>
            </Fragment>
          ))}
        </ul>
      )}
    </li>
  );
}

/** The picture opens a small menu: My profile and Sign out (#576, board 84). */
function PictureMenu({ avatar, onSignOut }: { avatar: ReactNode; onSignOut(): void }) {
  const { t } = useT();
  const item = "flex h-9 w-full items-center whitespace-nowrap rounded-md px-3 text-left text-sm hover:bg-slate-100 dark:hover:bg-slate-800";
  return (
    <details className="relative">
      <summary title={t("profile.myProfile")} className="flex h-9 cursor-pointer list-none items-center rounded-full p-0.5 hover:ring-2 hover:ring-teal-300 [&::-webkit-details-marker]:hidden">
        {/* The initials are decoration; the summary's name is the hidden text. */}
        <span aria-hidden="true">{avatar}</span>
        <span className="sr-only">{t("shell.accountMenu")}</span>
      </summary>
      <div className="absolute right-0 z-20 mt-1 w-44 rounded-md border border-slate-200 bg-white p-1 shadow-lg dark:border-slate-700 dark:bg-slate-900">
        <Link to="/me" className={item}>
          {t("profile.myProfile")}
        </Link>
        <button type="button" onClick={onSignOut} className={`${item} hidden sm:flex`}>
          {t("shell.signOut")}
        </button>
      </div>
    </details>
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
