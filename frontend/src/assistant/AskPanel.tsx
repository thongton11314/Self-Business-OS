// Ask from any screen (#388, decision 0044, board 46): ⌘K or the Ask button
// opens Ask beside the screen on a desktop. It sends the screen's address, with
// its tab and filters, so "these" means what is on screen. Still read-only
// (0015); on a phone Ask stays a full screen.
import { useRouterState } from "@tanstack/react-router";
import type { KeyboardEvent } from "react";
import { useAuth } from "../auth/auth";
import { ITEMS } from "../nav/menus";
import { useT, type MessageKey } from "../i18n";
import { AskScreen } from "./Ask";

/** "Bills and invoices · tab: bills" for the screen at this address. */
export function lookingAt(href: string, label: (key: MessageKey) => string): string {
  const [path, query = ""] = href.split("?", 2);
  const item = ITEMS.find((i) => i.path === path);
  const name = item ? label(`menu.${item.id}` as MessageKey) : path;
  const filters = [...new URLSearchParams(query)].map(([k, v]) => `${k}: ${v}`);
  return [name, ...filters].join(" · ");
}

export function AskPanel({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { api } = useAuth();
  const href = useRouterState({ select: (s) => s.location.href });
  const close = () => {
    onClose();
    document.getElementById("ask-button")?.focus();
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  };
  return (
    <aside
      aria-label={t("ask.panel")}
      onKeyDown={onKeyDown}
      className="sticky top-[49px] hidden h-[calc(100vh-49px)] w-[400px] shrink-0 flex-col gap-3 overflow-y-auto border-l border-slate-200 p-4 md:flex dark:border-slate-800"
    >
      <div className="flex items-center justify-between">
        <h2 className="text-lg font-semibold">{t("shell.ask")}</h2>
        <button type="button" aria-label={t("ask.close")} onClick={close} className="h-11 w-11 rounded-md text-xl text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800">
          ×
        </button>
      </div>
      <p className="rounded-md bg-slate-100 px-3 py-2 text-xs text-slate-700 dark:bg-slate-900 dark:text-slate-300">{t("ask.lookingAt", { screen: lookingAt(href, t) })}</p>
      {api ? <AskScreen api={api} screen={href} compact /> : <p>{t("ask.loading")}</p>}
      <p className="text-xs text-slate-600 dark:text-slate-400">{t("ask.panelNote")}</p>
    </aside>
  );
}
