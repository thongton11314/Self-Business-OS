import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { STORE_KEY, currentRelease } from "./persist";
import { ScreenDataCopy } from "./ScreenDataCopy";

function show(qc: QueryClient, auth: Partial<Auth>) {
  const value = { signIn: async () => {}, signOut: async () => {}, ...auth } as Auth;
  return render(
    <QueryClientProvider client={qc}>
      <AuthValueProvider value={value}>
        <ScreenDataCopy />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
}

const saved = (who: string) =>
  JSON.stringify({
    who,
    release: currentRelease(),
    state: {
      mutations: [],
      queries: [
        {
          queryKey: ["home"],
          queryHash: '["home"]',
          state: {
            data: { n: { $big: "5" } },
            dataUpdateCount: 1,
            dataUpdatedAt: 1,
            error: null,
            errorUpdateCount: 0,
            errorUpdatedAt: 0,
            fetchFailureCount: 0,
            fetchFailureReason: null,
            fetchMeta: null,
            isInvalidated: false,
            status: "success",
            fetchStatus: "idle",
          },
        },
      ],
    },
  });

beforeEach(() => sessionStorage.clear());

test("the signed-in person's copy is restored before the screen paints", () => {
  sessionStorage.setItem(STORE_KEY, saved("alice"));
  const qc = new QueryClient();
  show(qc, { state: "signed-in", principal: "alice" });
  expect(qc.getQueryData(["home"])).toEqual({ n: 5n });
});

test("signing out leaves no copy behind", () => {
  sessionStorage.setItem(STORE_KEY, saved("alice"));
  show(new QueryClient(), { state: "signed-out" });
  expect(sessionStorage.getItem(STORE_KEY)).toBeNull();
});
