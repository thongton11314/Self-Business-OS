// Browser tests against a local replica (#51). `npm run e2e` builds the app with
// the test sign-in, starts the replica and runs every spec on a phone and a desktop.
// The phone specs also run in iPhone Safari's engine (WebKit, #648); CI skips that
// project when a change doesn't touch frontend/ (E2E_IPHONE=0) to save minutes.
import { defineConfig, devices } from "@playwright/test";

// The sandbox's preinstalled Chromium; CI installs its own with `playwright install`.
// Chromium projects only: WebKit has its own browser.
const chromium = process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {};

/** The specs the iPhone project runs (#648): sign-in with axe, phone fit, tap targets, screens. */
const IPHONE_SPECS = ["smoke.spec.ts", "phone-fit.spec.ts", "tap-targets.spec.ts", "phone-screens.spec.ts"];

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
  },
  projects: [
    // Android Chrome. Specs that check phone layout skip unless `isMobile`.
    { name: "phone", use: { ...devices["Pixel 7"], launchOptions: chromium } },
    // iPhone Safari's engine: only the phone specs, so it adds a few minutes, not a full run.
    ...(process.env.E2E_IPHONE === "0" ? [] : [{ name: "iphone", testMatch: IPHONE_SPECS, use: { ...devices["iPhone 15"] } }]),
    { name: "desktop", use: { ...devices["Desktop Chrome"], launchOptions: chromium, viewport: { width: 1280, height: 800 } } },
  ],
});
