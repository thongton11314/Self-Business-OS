// Browser tests against a local replica (#51). `npm run e2e` builds the app with
// the test sign-in, starts the replica and runs every spec on a phone and a desktop.
import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  // The staging smoke runs after a deploy, with its own config (#188).
  testIgnore: "staging/**",
  globalSetup: "./e2e/replica.mjs",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  timeout: 60_000,
  expect: { timeout: 15_000 },
  use: {
    baseURL: "http://localhost:4173",
    trace: "off",
    // CI on main sets E2E_SCREENSHOTS to keep one per test as an artifact (#439).
    screenshot: process.env.E2E_SCREENSHOTS ? "on" : "only-on-failure",
    // The sandbox's preinstalled Chromium; CI installs its own with `playwright install`.
    launchOptions: process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {},
  },
  projects: [
    { name: "phone", use: { ...devices["Pixel 7"] } },
    { name: "desktop", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
  ],
});
