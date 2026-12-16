// A link to an app path that may carry a query, such as `/bills?tab=bills&bill=4`
// (#365). The router's Link re-encodes query values, so paths that come from the
// canister (alerts, tasks, Ask) go through this: a normal click navigates inside
// the app, and opening in a new tab or copying the link still works.
import { useRouter } from "@tanstack/react-router";
import type { MouseEvent, ReactNode } from "react";

export function AppLink({ path, className, current, children }: { path: string; className?: string; /** Marks the menu item for this screen. */ current?: boolean; children: ReactNode }) {
  const router = useRouter({ warn: false });
  const onClick = (e: MouseEvent<HTMLAnchorElement>) => {
    if (!router || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    e.preventDefault();
    void router.history.push(path);
  };
  return (
    <a href={path} className={className} onClick={onClick} aria-current={current ? "page" : undefined}>
      {children}
    </a>
  );
}
