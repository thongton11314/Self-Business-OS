import { HealthKey } from "../bindings/organization/organization";
import { shownHealth } from "./health";

test("green shows only with sales and a target behind it (#575)", () => {
  expect(shownHealth(HealthKey.Green, 4_122_000n, 2_500n)).toBe("good");
  expect(shownHealth(HealthKey.Green, 0n, 2_500n)).toBe("nodata");
  expect(shownHealth(HealthKey.Green, 3_000n, undefined)).toBe("notarget");
  // Views without targets judge only the sales.
  expect(shownHealth(HealthKey.Green, 3_000n, null)).toBe("good");
  expect(shownHealth(HealthKey.Green, 0n, null)).toBe("nodata");
});

test("amber and red keep their color, with or without sales", () => {
  expect(shownHealth(HealthKey.Amber, 0n, undefined)).toBe("watch");
  expect(shownHealth(HealthKey.Red, 0n, undefined)).toBe("act");
});
