// Settings › Approvals: who checks each company's bookkeeping (decision 0083, board 127).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import { Principal } from "@icp-sdk/core/principal";

const me = Principal.fromText("aaaaa-aa");
const other = Principal.anonymous();
const api = {
  bookkeeping_checks: vi.fn(async () => ({
    __kind__: "Ok" as const,
    Ok: [
      {
        legal_entity_id: 2n,
        name: "Lotus Petal Nails & Spa LLC",
        bookkeepers: [
          { principal: me, name: "Thong" },
          { principal: other, name: "Jessica Lam" },
        ],
        second_person: true,
        self_approved_recently: 0,
      },
      { legal_entity_id: 3n, name: "Golden Crumb Bakery LLC", bookkeepers: [{ principal: me, name: "Thong" }], second_person: false, self_approved_recently: 7 },
    ],
  })),
};
vi.mock("../auth/auth", () => ({ useAuth: () => ({ api, principal: "aaaaa-aa" }) }));

import { ChecksSection } from "./AdminPage";

test("each company says who checks its entries and how many were self-approved", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ChecksSection />
    </QueryClientProvider>,
  );
  const lotus = (await screen.findByText("Lotus Petal Nails & Spa LLC")).closest("tr")!;
  expect(within(lotus).getByText("You, Jessica Lam")).toBeInTheDocument();
  expect(within(lotus).getByText("Second person checks")).toBeInTheDocument();
  const crumb = screen.getByText("Golden Crumb Bakery LLC").closest("tr")!;
  expect(within(crumb).getByText("You approve your own")).toBeInTheDocument();
  expect(within(crumb).getByText("7")).toBeInTheDocument();
});
