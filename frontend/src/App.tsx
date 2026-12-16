import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { useState } from "react";
import { AuthProvider } from "./auth/auth";
import { ScreenDataCopy } from "./cache/ScreenDataCopy";
import { makeRouter, queryClient } from "./router";
import { MaintenanceNotice } from "./shell/maintenance";
import { UnreachableBanner } from "./shell/unreachable";

export default function App() {
  const [router] = useState(() => makeRouter());
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <ScreenDataCopy />
        <RouterProvider router={router} />
        <MaintenanceNotice onRetry={() => void queryClient.invalidateQueries()} />
        <UnreachableBanner />
      </AuthProvider>
    </QueryClientProvider>
  );
}
