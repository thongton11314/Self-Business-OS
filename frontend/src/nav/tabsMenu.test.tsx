import { createMemoryHistory, createRootRoute, createRoute, createRouter, Link, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { useTabParam } from "./tabs";

// Bank > Reconcile in the side menu while the inbox is open: the screen stays
// mounted and only ?tab= changes. The tab must follow (staging bug, 2026-12-17).
function Bank() {
  const [tab, setTab] = useTabParam(["inbox", "reconcile", "accounts"] as const, "inbox");
  return (
    <>
      <Link to="/bank" search={{ tab: "reconcile" }}>
        Reconcile
      </Link>
      <Link to="/bank" search={{ tab: "accounts" }}>
        Accounts and feeds
      </Link>
      <button type="button" onClick={() => setTab("inbox")}>
        Inbox
      </button>
      <p>showing {tab}</p>
    </>
  );
}

function open(at: string) {
  const root = createRootRoute({ component: Outlet });
  const bank = createRoute({ getParentRoute: () => root, path: "/bank", component: Bank });
  const router = createRouter({ routeTree: root.addChildren([bank]), history: createMemoryHistory({ initialEntries: [at] }) });
  render(<RouterProvider router={router} />);
  return router;
}

test("a menu link to another tab of the open screen switches the tab", async () => {
  open("/bank?tab=inbox");
  expect(await screen.findByText("showing inbox")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Reconcile"));
  expect(await screen.findByText("showing reconcile")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Accounts and feeds"));
  expect(await screen.findByText("showing accounts")).toBeInTheDocument();
});

test("the screen's own tabs and back both keep the tab and the address in step", async () => {
  const router = open("/bank?tab=reconcile");
  expect(await screen.findByText("showing reconcile")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Inbox"));
  expect(await screen.findByText("showing inbox")).toBeInTheDocument();
  expect(router.history.location.search).toBe("?tab=inbox");
  router.history.back();
  expect(await screen.findByText("showing reconcile")).toBeInTheDocument();
});
