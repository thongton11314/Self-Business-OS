// Clock-in check (#444): a place checks who clocks in with Face ID. The owner,
// who also works a shift there, sets up Face ID on this phone and clocks in in
// one go; the canister checks the passkey's signature and Team now shows
// "✓ Face ID". Chromium's virtual authenticator stands in for Face ID.
//
// The place, the owner's directory record and job are made with the canister
// API first (the People screens have their own tests). Runs on a phone and a
// desktop against the same replica: the second run is a new phone for the
// same person, so it is flagged "new phone". It clocks out at the end.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { Ed25519KeyIdentity } from "@icp-sdk/core/identity";
import { createActor, type Organization } from "../src/bindings/organization/organization";
import { BasisKey, ClockCheckMode, EntityTypeKey, NodeKindKey, PayTypeKey } from "../src/bindings/organization/enums";

const PLACE = "Clock-check cafe";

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

/** A place that checks with Face ID, and the owner working there. Safe to run twice. */
async function setUpPlace() {
  const api = owner();
  const day = 86_400_000_000_000n;
  const now = BigInt(Date.now()) * 1_000_000n;
  const mine = ok(await api.my_time(now - day, now + day));
  if (mine.places.some((p) => p.check === ClockCheckMode.FaceId)) return;
  const company = ok(
    await api.create_legal_entity({
      name: "Clock-check company",
      entity_type: EntityTypeKey.Company,
      fiscal_year_start_month: 1,
      basis: BasisKey.Accrual,
      time_zone: "America/Chicago",
    }),
  );
  const place = ok(await api.create_unit({ legal_entity_id: company, kind: NodeKindKey.Location, name: PLACE, time_zone: "America/Chicago" }));
  const me = mine.in_directory ? undefined : ok(await api.join_directory("Sam Owner", null));
  const person = me ?? ok(await api.my_profile()).person!.id;
  ok(await api.save_job({ person_id: person, company_id: company, location_id: place, start_date: "2026-01-01", pay_type: PayTypeKey.Hourly }));
  ok(await api.set_clock_check(place, ClockCheckMode.FaceId));
}

/** Face ID on this phone: a platform authenticator that verifies the user. */
async function faceId(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
  });
}

test("the owner sets up Face ID and clocks in at a place that checks", async ({ page }, info) => {
  await setUpPlace();
  await faceId(page);

  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  // Owners open Time on Team hours (#535); clocking in is on the Clock tab.
  await page.goto("/time?tab=clock");
  await page.getByRole("button", { name: "Clock in", exact: true }).click();
  await expect(page.getByText("One quick step before you clock in")).toBeVisible();
  const { violations } = await new AxeBuilder({ page }).analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);

  await page.getByRole("button", { name: "Set up Face ID and clock in" }).click();
  await expect(page.getByText(new RegExp(`Clocked in at ${PLACE}`))).toBeVisible();

  // Team now: the clock-in was checked; the second phone is flagged as new.
  const row = page.getByRole("listitem").filter({ hasText: "Sam Owner" }).filter({ hasText: "✓ Face ID" });
  await expect(row).toBeVisible();
  if (info.project.name !== "phone") await expect(row).toContainText("new phone");

  // The check settings show the place set to Face ID.
  await expect(page.getByRole("combobox", { name: PLACE })).toHaveValue("FaceId");

  await page.getByRole("button", { name: "Clock out" }).first().click();
  await expect(page.getByRole("button", { name: /Clock in/ }).first()).toBeVisible();
});
