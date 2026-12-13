// Restores and keeps the tab's copy of screen data for the signed-in person (#183).
import { useQueryClient } from "@tanstack/react-query";
import { useLayoutEffect } from "react";
import { useAuth } from "../auth/auth";
import { keepCopy, restoreCopy, wipeCopy } from "./persist";

export function ScreenDataCopy() {
  const { state, principal } = useAuth();
  const qc = useQueryClient();
  // A layout effect runs before the first paint, so restored data shows at once.
  useLayoutEffect(() => {
    if (state === "signed-out") {
      wipeCopy();
      return;
    }
    if (state !== "signed-in" || !principal) return;
    restoreCopy(qc, principal);
    return keepCopy(qc, principal);
  }, [state, principal, qc]);
  return null;
}
