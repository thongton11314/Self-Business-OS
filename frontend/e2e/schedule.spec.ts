// Work schedules (#461, board 59): the owner, who also works at a place, plans
// a shift next week, publishes it and sees it on Today as their next shift,
// then takes it off so the replica ends as it started. The reminder timing is
// covered by the canister's core tests.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { Ed25519KeyIdentity } from "@icp-sdk/core/identity";
import { createActor, type Organization } from "../src/bindings/organization/organization";
import { BasisKey, EntityTypeKey, NodeKindKey, PayTypeKey } from "../src/bindings/organization/enums";

function owner(): Organization {
  const canister = process.env.E2E_ORGANIZATION;
  if (!canister) throw new Error("E2E_ORGANIZATION is set by e2e/replica.mjs");
  const identity = Ed25519KeyIdentity.generate(new Uint8Array(32).fill(7));
  return createActor(canister, { agentOptions: { identity, host: "http://localhost:4173", shouldFetchRootKey: true } });
}

function ok<T>(r: { __kind__: "Ok"; Ok: T } | { __kind__: "Err"; Err: unknown }): T {
  if (r.__kind__ === "Err") throw new Error(JSON.stringify(r.Err, (_, v) => (typeof v === "bigint" ? v.toString() : v)));
  return r.Ok;
}

/** The owner works at a place (made here unless an earlier test did). Returns its name. */
async function workPlace(): Promise<string> {
  const api = owner();
  const day = 86_400_000_000_000n;
  const now = BigInt(Date.now()) * 1_000_000n;
  const mine = ok(await api.my_time(now - day, now + day));
  const nodes = ok(await api.list_nodes());
  const have = mine.places[0];
  if (have) return nodes.find((n) => n.id === have.place_id)!.name;
  const company = ok(
    await api.create_legal_entity({ name: "Schedule company", entity_type: EntityTypeKey.Company, fiscal_year_start_month: 1, basis: BasisKey.Accrual, time_zone: "America/Chicago" }),
  );
  const place = ok(await api.create_unit({ legal_entity_id: company, kind: NodeKindKey.Location, name: "Schedule cafe", time_zone: "America/Chicago" }));
  const person = mine.in_directory ? ok(await api.my_profile()).person!.id : ok(await api.join_directory("Sam Owner", null));
  ok(await api.save_job({ person_id: person, company_id: company, location_id: place, start_date: "2026-01-01", pay_type: PayTypeKey.Hourly }));
  return "Schedule cafe";
}

test("the owner plans and publishes a shift and sees it on Today", async ({ page }) => {
  const place = await workPlace();
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  await page.goto("/time?tab=schedule");
  const plan = page.getByRole("region", { name: "Plan the week" }).or(page.locator("section[aria-labelledby=schedule-title]"));
  await plan.getByLabel("Place").selectOption({ label: place });
  await plan.getByRole("button", { name: "Next week" }).click();
  await expect(plan.getByRole("button", { name: "Add a shift" })).toBeVisible();
  await plan.getByLabel("Starts").fill("09:00");
  await plan.getByLabel("Ends").fill("17:00");
  await plan.getByRole("button", { name: "Add a shift" }).click();
  await expect(plan.getByText("Shift added as a draft")).toBeVisible();
  await expect(plan.getByText(/9:00 AM – 5:00 PM/)).toBeVisible();
  await plan.getByRole("button", { name: /Publish to the team/ }).click();
  await expect(plan.getByText(/Published 1 shifts/)).toBeVisible();

  const { violations } = await new AxeBuilder({ page }).include("section[aria-labelledby=schedule-title]").analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);

  await page.goto("/today");
  await expect(page.getByRole("region", { name: "My shifts" })).toContainText(/Next shift: .*9:00 AM – 5:00 PM/);

  await page.goto("/time?tab=schedule");
  await plan.getByLabel("Place").selectOption({ label: place });
  await plan.getByRole("button", { name: "Next week" }).click();
  await plan
    .getByRole("button", { name: /^Remove .* shift on/ })
    .first()
    .click();
  await expect(plan.getByText("Shift removed")).toBeVisible();
});
